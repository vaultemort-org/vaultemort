use crate::{MeshTopic, utils::identity};
use anyhow::Result;

#[cfg(target_arch = "wasm32")]
use anyhow::ensure;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    address_lookup::MemoryLookup,
    endpoint::{RecvStream, SendStream, presets},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use iroh_blobs::{
    BlobsProtocol, Hash,
    api::downloader::{Downloader, Shuffled},
    store::mem::MemStore,
};
use iroh_gossip::{Event as GossipEvent, Gossip, GossipReceiver, GossipSender};

#[cfg(not(target_arch = "wasm32"))]
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::{
    Stream, StreamExt,
    future::Boxed as BoxedFuture,
    task::{self, JoinHandle},
    time::{self, Instant, SystemTime},
};

#[cfg(not(target_arch = "wasm32"))]
use std::net::{Ipv4Addr, Ipv6Addr};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};

#[cfg(not(target_arch = "wasm32"))]
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

#[cfg(not(target_arch = "wasm32"))]
const PROBE_REQUEST_PREFIX: &[u8] = b"vaultemort:probe:v1:";

#[cfg(not(target_arch = "wasm32"))]
const PROBE_RESPONSE_PREFIX: &[u8] = b"vaultemort:peer:v1:";

#[cfg(not(target_arch = "wasm32"))]
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
pub const DEFAULT_PROBE_PORT: u16 = 11204;

const SELECTION_BODY_BYTES: usize = 48;
const SELECTION_MAC_BYTES: usize = 32;
const SELECTION_FRAME_BYTES: usize = SELECTION_BODY_BYTES + SELECTION_MAC_BYTES;
const MAX_VERSION_SKEW: Duration = Duration::from_secs(10 * 60);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(10);
const MAX_SYNC_FAILURES: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub admins_version: u64,
    pub version: u64,
    pub hash: Hash,
}

#[derive(Default, Debug)]
struct SelectionState {
    advertised: Option<Selection>,
    candidate: Option<Selection>,
}

#[derive(Debug)]
pub(crate) enum MeshEvent {
    Synced {
        peer: EndpointId,
        result: Result<(), String>,
    },
    Updated {
        from: Option<EndpointId>,
    },
    NeighborUp(EndpointId),
    NeighborDown(EndpointId),
    GossipLagged,
}

#[derive(Clone)]
pub enum PeerTarget {
    Endpoint(EndpointAddr),
    Probe(IpAddr, Option<u16>),
}

#[derive(Clone)]
pub struct NetworkConfig {
    pub bind: Vec<SocketAddr>,
    pub relay: RelayMode,
    pub mdns: bool,
    pub dns: bool,
    pub peers: Vec<EndpointAddr>,
    pub probe_peers: Vec<SocketAddr>,
    pub probe_port: u16,
    pub check_timeout: Duration,
}

pub fn parse_peer(value: &str) -> Result<PeerTarget, &'static str> {
    let value = value.trim();

    if let Some((id, socket)) = value.split_once('@') {
        let id = id.parse().map_err(|_| "invalid iroh endpoint ID")?;
        let address = socket.parse().map_err(|_| "expected IP:port after @")?;
        let endpoint = EndpointAddr::new(id).with_ip_addr(address);

        return Ok(PeerTarget::Endpoint(endpoint));
    }

    if let Ok(id) = value.parse::<EndpointId>() {
        return Ok(PeerTarget::Endpoint(EndpointAddr::new(id)));
    }

    if let Ok(addr) = value.parse::<SocketAddr>() {
        return Ok(PeerTarget::Probe(addr.ip(), Some(addr.port())));
    }

    let bare_ip = value.trim_start_matches('[').trim_end_matches(']');
    let ip = bare_ip
        .parse()
        .map_err(|_| "expected <ID>, <ID@IP:port>, <IP>, or <IP:port>")?;

    Ok(PeerTarget::Probe(ip, None))
}

pub fn resolve_peers(
    targets: Vec<PeerTarget>,
    probe_port: u16,
) -> (Vec<EndpointAddr>, Vec<SocketAddr>) {
    let mut peers = Vec::new();
    let mut probe_peers = Vec::new();

    for target in targets {
        match target {
            PeerTarget::Endpoint(addr) => peers.push(addr),
            PeerTarget::Probe(ip, port) => {
                let port = port.unwrap_or(probe_port);

                if port != 0 {
                    probe_peers.push(SocketAddr::new(ip, port));
                }
            }
        }
    }

    (peers, probe_peers)
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            bind: Vec::new(),
            relay: RelayMode::Default,
            mdns: false,
            dns: true,
            peers: Vec::new(),
            probe_peers: Vec::new(),
            probe_port: DEFAULT_PROBE_PORT,
            check_timeout: Duration::from_secs(20),
        }
    }
}

pub(crate) struct Mesh {
    router: Router,
    pub accepted: watch::Sender<Option<Hash>>,
    pub events: mpsc::UnboundedReceiver<MeshEvent>,
    events_sender: mpsc::UnboundedSender<MeshEvent>,
    selection: Arc<StdMutex<SelectionState>>,
    sync_key: [u8; 32],
    in_flight: Arc<StdMutex<HashSet<EndpointId>>>,
    sync_timeout: Duration,
    shutdown: CancellationToken,
    gossip_sender: GossipSender,
    gossip_task: JoinHandle<()>,
    vault_id: String,
    blobs: MemStore,
    downloader: Downloader,
    pub(crate) lookup: MemoryLookup,
    #[cfg(not(target_arch = "wasm32"))]
    probe_peers: Vec<SocketAddr>,
    #[cfg(not(target_arch = "wasm32"))]
    probe_task: Option<JoinHandle<()>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub discovery: Pin<Box<dyn Stream<Item = EndpointAddr> + Send + Sync>>,
    #[cfg(target_arch = "wasm32")]
    pub discovery: Pin<Box<dyn Stream<Item = EndpointAddr>>>,
    pub peers: BTreeMap<EndpointId, EndpointAddr>,
    pub active_neighbors: HashSet<EndpointId>,
    pub synced_peers: HashSet<EndpointId>,
    pinned_peers: HashSet<EndpointId>,
    sync_failures: HashMap<EndpointId, u8>,
}

pub(crate) struct Peers {
    pub(crate) next_attempt: Instant,
    delay: Duration,
}

pub(crate) fn bootstrap_peers(
    config: &NetworkConfig,
    root: EndpointId,
    token_peers: &[EndpointId],
) -> Vec<EndpointAddr> {
    let mut peers = config.peers.clone();
    let can_resolve_id = config.dns || !matches!(config.relay, RelayMode::Disabled);
    if can_resolve_id {
        peers.push(EndpointAddr::new(root));
        for &peer in token_peers {
            peers.push(EndpointAddr::new(peer));
        }
    }

    peers
}

pub(crate) async fn open(
    key: SecretKey,
    topic: &MeshTopic,
    config: &NetworkConfig,
) -> Result<Mesh> {
    let lookup = MemoryLookup::new();
    let endpoint = bind_endpoint(key, config, &lookup).await?;
    let discovery = discover_lan_peers(&endpoint, config.mdns).await?;

    let blobs = MemStore::default();
    let gossip = Gossip::builder().spawn(endpoint.clone());
    let gossip_topic = gossip
        .subscribe(identity::gossip_topic_id(topic), vec![])
        .await?;
    let (gossip_sender, gossip_receiver) = gossip_topic.split();

    let vault_id = identity::topic_vault_id(topic);
    let sync_key = identity::topic_sync_key(topic);
    let selection = Arc::new(StdMutex::new(SelectionState::default()));
    let (events_sender, events) = mpsc::unbounded_channel();
    let gossip_task = spawn_gossip_listener(
        gossip_receiver,
        selection.clone(),
        sync_key,
        events_sender.clone(),
    );

    #[cfg(not(target_arch = "wasm32"))]
    let probe_task = start_probe_responder(&endpoint, &vault_id, config).await;

    let downloader = blobs.downloader(&endpoint);
    let (accepted, revisions) = watch::channel(None);
    let sync_handler = VaultSync {
        selection: selection.clone(),
        sync_key,
        events: events_sender.clone(),
    };
    let router = Router::builder(endpoint)
        .accept(sync_protocol(&vault_id), sync_handler)
        .accept(
            confirmation_protocol(&vault_id),
            AcceptedRevision(revisions),
        )
        .accept(iroh_blobs::ALPN, BlobsProtocol::new(&blobs, None))
        .accept(iroh_gossip::ALPN, gossip)
        .spawn();

    Ok(Mesh {
        accepted,
        router,
        events,
        events_sender,
        selection,
        sync_key,
        in_flight: Arc::new(StdMutex::new(HashSet::new())),
        sync_timeout: config.check_timeout,
        shutdown: CancellationToken::new(),
        gossip_sender,
        gossip_task,
        vault_id,
        blobs,
        downloader,
        discovery,
        lookup,
        #[cfg(not(target_arch = "wasm32"))]
        probe_peers: config.probe_peers.clone(),
        #[cfg(not(target_arch = "wasm32"))]
        probe_task,
        peers: BTreeMap::new(),
        active_neighbors: HashSet::new(),
        synced_peers: HashSet::new(),
        pinned_peers: HashSet::new(),
        sync_failures: HashMap::new(),
    })
}

#[derive(Debug)]
struct VaultSync {
    selection: Arc<StdMutex<SelectionState>>,
    sync_key: [u8; 32],
    events: mpsc::UnboundedSender<MeshEvent>,
}

impl ProtocolHandler for VaultSync {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        let peer = connection.remote_id();
        let (mut send, mut recv) = connection.accept_bi().await?;

        let incoming = read_selection(&mut recv, &self.sync_key).await;
        let incoming = match incoming {
            Ok(selection) => selection,
            Err(error) => {
                let _ = self.events.send(MeshEvent::Synced {
                    peer,
                    result: Err(error.to_string()),
                });
                return Err(AcceptError::from_err(std::io::Error::other(error)));
            }
        };

        let current = self.selection.lock().unwrap().advertised;
        write_selection(&mut send, current, &self.sync_key)
            .await
            .map_err(|error| AcceptError::from_err(std::io::Error::other(error)))?;
        let _ = send.finish();
        let _ = send.stopped().await;

        if let Some(incoming) = incoming {
            record_candidate(&self.selection, incoming, &self.events, Some(peer));
        }

        let _ = self.events.send(MeshEvent::Synced {
            peer,
            result: Ok(()),
        });

        Ok(())
    }
}

// Only report revisions accepted by the replica, never a pending document entry.
#[derive(Debug)]
struct AcceptedRevision(watch::Receiver<Option<Hash>>);

impl ProtocolHandler for AcceptedRevision {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        let mut revisions = self.0.clone();
        let mut stream = connection.open_uni().await?;
        loop {
            let current = *revisions.borrow_and_update();
            if let Some(hash) = current {
                stream
                    .write_all(hash.as_bytes())
                    .await
                    .map_err(AcceptError::from_err)?;
            }
            tokio::select! {
                _ = connection.closed() => return Ok(()),
                changed = revisions.changed() => if changed.is_err() { return Ok(()); },
            }
        }
    }
}

fn sync_protocol(vault_id: &str) -> String {
    format!("vaultemort/sync/2/{vault_id}")
}

fn confirmation_protocol(vault_id: &str) -> String {
    format!("vaultemort/accepted/1/{vault_id}")
}

#[cfg(test)]
pub(crate) async fn confirmation_only_peer(
    topic: &MeshTopic,
    config: &NetworkConfig,
) -> Result<(Router, watch::Sender<Option<Hash>>)> {
    let endpoint = bind_endpoint(SecretKey::generate(), config, &MemoryLookup::new()).await?;
    let (accepted, revisions) = watch::channel(None);
    let protocol = confirmation_protocol(&identity::topic_vault_id(topic));
    let router = Router::builder(endpoint)
        .accept(protocol, AcceptedRevision(revisions))
        .spawn();
    Ok((router, accepted))
}

#[cfg(test)]
pub(crate) struct TestPeer {
    mesh: Mesh,
}

#[cfg(test)]
impl TestPeer {
    pub(crate) async fn start(topic: &MeshTopic) -> Result<Self> {
        let config = NetworkConfig {
            bind: vec!["127.0.0.1:0".parse()?],
            relay: RelayMode::Disabled,
            mdns: false,
            dns: false,
            probe_port: 0,
            ..NetworkConfig::default()
        };
        let mesh = open(SecretKey::generate(), topic, &config).await?;
        Ok(Self { mesh })
    }

    pub(crate) fn addr(&self) -> EndpointAddr {
        address(&self.mesh)
    }

    pub(crate) async fn add_blob(&self, bytes: &[u8]) -> Result<()> {
        self.mesh
            .blobs
            .add_slice(bytes)
            .with_named_tag(b"vaultemort-test")
            .await?;
        Ok(())
    }

    pub(crate) async fn next_event(&mut self) -> Option<MeshEvent> {
        self.mesh.events.recv().await
    }

    pub(crate) async fn download_from(&self, hash: Hash, peer: EndpointId) -> Result<Vec<u8>> {
        let addr = remote_address(self.mesh.router.endpoint(), peer).await;
        self.mesh.lookup.add_endpoint_info(addr);
        self.mesh
            .blobs
            .downloader(self.mesh.router.endpoint())
            .download(hash, [peer])
            .await?;
        let bytes = self.mesh.blobs.get_bytes(hash).await?;
        Ok(bytes.to_vec())
    }

    pub(crate) fn advertise(&self, admins_version: u64, version: u64, hash: Hash) {
        confirm_selection(
            &self.mesh,
            Selection {
                admins_version,
                version,
                hash,
            },
        );
    }

    pub(crate) async fn publish_bytes(
        &self,
        admins_version: u64,
        version: u64,
        bytes: Vec<u8>,
    ) -> Result<Hash> {
        let hash = Hash::new(&bytes);
        self.add_blob(&bytes).await?;
        let next = Selection {
            admins_version,
            version,
            hash,
        };
        confirm_selection(&self.mesh, next);
        let payload = encode_selection(next, &self.mesh.sync_key).to_vec();
        let _ = self.mesh.gossip_sender.broadcast(payload.into()).await;
        Ok(hash)
    }

    pub(crate) fn selected_hash(&self) -> Option<Hash> {
        selected(&self.mesh).map(|entry| entry.hash)
    }

    pub(crate) async fn shutdown(self) -> Result<()> {
        close(self.mesh).await
    }
}

#[cfg(test)]
pub(crate) fn advertise(mesh: &Mesh, admins_version: u64, version: u64, hash: Hash) {
    confirm_selection(
        mesh,
        Selection {
            admins_version,
            version,
            hash,
        },
    );
}

#[cfg(test)]
pub(crate) fn offer_candidate(mesh: &Mesh, admins_version: u64, version: u64, hash: Hash) {
    record_candidate(
        &mesh.selection,
        Selection {
            admins_version,
            version,
            hash,
        },
        &mesh.events_sender,
        None,
    );
}

pub(crate) fn wait_for_confirmation(
    mesh: &Mesh,
    peer_id: EndpointId,
    expected: Hash,
) -> BoxedFuture<Result<()>> {
    let endpoint = mesh.router.endpoint().clone();
    let protocol = confirmation_protocol(&mesh.vault_id);
    Box::pin(async move {
        let peer = remote_address(&endpoint, peer_id).await;
        let connection = endpoint.connect(peer, protocol.as_bytes()).await?;
        let mut stream = connection.accept_uni().await?;
        let mut received = [0; 32];
        loop {
            stream.read_exact(&mut received).await?;
            if &received == expected.as_bytes() {
                return Ok(());
            }
        }
    })
}

pub(crate) fn address(mesh: &Mesh) -> EndpointAddr {
    mesh.router.endpoint().addr()
}

pub(crate) fn add_peer(mesh: &mut Mesh, peer: EndpointAddr) -> bool {
    if peer.id == address(mesh).id {
        return false;
    }

    mesh.sync_failures.remove(&peer.id);

    let known = mesh
        .peers
        .entry(peer.id)
        .or_insert_with(|| EndpointAddr::new(peer.id));

    let before = known.addrs.len();
    known.addrs.extend(peer.addrs);
    let added = known.addrs.len() > before;
    if added {
        mesh.lookup.add_endpoint_info(known.clone());
    }

    added
}

pub(crate) async fn connect(mesh: &Mesh) -> Result<()> {
    let mut join_ids = Vec::new();
    let mut sync_peers = Vec::new();
    for peer in mesh.peers.values() {
        let is_active_neighbor = mesh.active_neighbors.contains(&peer.id);
        if !is_active_neighbor {
            join_ids.push(peer.id);
        }

        if !is_active_neighbor || !mesh.synced_peers.contains(&peer.id) {
            sync_peers.push(peer.clone());
        }
    }

    if !join_ids.is_empty() {
        let _ = mesh.gossip_sender.join_peers(join_ids).await;
    }

    for peer in sync_peers {
        spawn_selection_exchange(mesh, peer);
    }

    Ok(())
}

pub(crate) async fn sync_peer(mesh: &Mesh, peer: EndpointAddr) -> Result<()> {
    let _ = mesh.gossip_sender.join_peers(vec![peer.id]).await;
    spawn_selection_exchange(mesh, peer);
    Ok(())
}

pub(crate) async fn publish(
    mesh: &Mesh,
    admins_version: u64,
    version: u64,
    bytes: Vec<u8>,
) -> Result<()> {
    let hash = Hash::new(&bytes);
    mesh.blobs
        .add_slice(&bytes)
        .with_named_tag(b"vaultemort-vault")
        .await?;

    let next = Selection {
        admins_version,
        version,
        hash,
    };
    confirm_selection(mesh, next);

    let peer_ids: Vec<EndpointId> = mesh.peers.keys().copied().collect();
    if !peer_ids.is_empty() {
        let _ = mesh.gossip_sender.join_peers(peer_ids).await;
    }

    let payload = encode_selection(next, &mesh.sync_key).to_vec();
    let _ = mesh.gossip_sender.broadcast(payload.into()).await;

    for peer in mesh.peers.values().cloned() {
        spawn_selection_exchange(mesh, peer);
    }

    Ok(())
}

pub(crate) fn selected(mesh: &Mesh) -> Option<Selection> {
    let state = mesh.selection.lock().unwrap();
    state.candidate.or(state.advertised)
}

pub(crate) fn confirm_selection(mesh: &Mesh, verified: Selection) {
    let mut state = mesh.selection.lock().unwrap();

    let replaces_advertised = match state.advertised {
        None => true,
        Some(existing) => is_newer(verified, existing),
    };
    if replaces_advertised {
        state.advertised = Some(verified);
    }

    let clears_candidate = state
        .candidate
        .is_some_and(|pending| pending.hash == verified.hash || !is_newer(pending, verified));
    if clears_candidate {
        state.candidate = None;
    }
}

pub(crate) fn reject_candidate(mesh: &Mesh, hash: Hash) {
    let mut state = mesh.selection.lock().unwrap();
    if state.candidate.is_some_and(|pending| pending.hash == hash) {
        state.candidate = None;
    }
}

pub(crate) async fn content(mesh: &Mesh, hash: Hash) -> Option<Vec<u8>> {
    let bytes = mesh.blobs.get_bytes(hash).await.ok()?;
    let content = bytes.to_vec();
    Some(content)
}

pub(crate) async fn restore_content(mesh: &Mesh, bytes: &[u8]) -> Result<()> {
    mesh.blobs
        .add_slice(bytes)
        .with_named_tag(b"vaultemort-recovery")
        .await?;
    Ok(())
}

pub(crate) fn recover(mesh: &Mesh, hash: Hash) -> BoxedFuture<Result<()>> {
    let downloader = mesh.downloader.clone();
    let peers = mesh.peers.keys().copied().collect();

    Box::pin(async move {
        downloader.download(hash, Shuffled::new(peers)).await?;
        Ok(())
    })
}

// A one-shot publisher also serves the announced blob briefly so reachable peers can pull it.
pub(crate) async fn serve_announcement(mesh: &mut Mesh, network: &NetworkConfig) {
    if mesh.peers.is_empty() && !network.mdns {
        return;
    }

    let window = network.check_timeout.min(Duration::from_secs(1));
    let deadline = Instant::now() + window;

    loop {
        tokio::select! {
            _ = time::sleep_until(deadline) => return,
            Some(peer) = mesh.discovery.next() => {
                add_peer(mesh, peer.clone());
                let _ = sync_peer(mesh, peer).await;
            }
        }
    }
}

pub(crate) async fn close(mesh: Mesh) -> Result<()> {
    mesh.shutdown.cancel();
    mesh.gossip_task.abort();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(task) = mesh.probe_task {
        task.abort();
    }
    mesh.router.shutdown().await?;
    Ok(())
}

pub(crate) async fn load_peers(mesh: &mut Mesh, bootstrap: &[EndpointAddr]) -> Peers {
    for peer in bootstrap {
        mesh.pinned_peers.insert(peer.id);
        add_peer(mesh, peer.clone());
    }

    #[cfg(not(target_arch = "wasm32"))]
    for peer in probe_peers(&mesh.probe_peers, &mesh.vault_id).await {
        mesh.pinned_peers.insert(peer.id);
        add_peer(mesh, peer);
    }

    let delay = Duration::from_secs(1);
    Peers {
        next_attempt: Instant::now() + delay,
        delay,
    }
}

pub(crate) async fn remember_peer(mesh: &mut Mesh, id: EndpointId) {
    let address = remote_address(mesh.router.endpoint(), id).await;
    add_peer(mesh, address);
}

pub(crate) fn record_sync_failure(mesh: &mut Mesh, id: EndpointId) {
    if mesh.pinned_peers.contains(&id)
        || mesh.active_neighbors.contains(&id)
        || !mesh.peers.contains_key(&id)
    {
        return;
    }

    let failures = mesh.sync_failures.get(&id).copied().unwrap_or(0) + 1;
    if failures < MAX_SYNC_FAILURES {
        mesh.sync_failures.insert(id, failures);
        return;
    }

    mesh.sync_failures.remove(&id);
    mesh.peers.remove(&id);
    mesh.active_neighbors.remove(&id);
    mesh.synced_peers.remove(&id);
    mesh.lookup.remove_endpoint_info(id);
}

pub(crate) async fn reconnect_if_due(peers: &mut Peers, mesh: &mut Mesh) -> Result<()> {
    if Instant::now() < peers.next_attempt {
        return Ok(());
    }

    peers.delay = (peers.delay * 2).min(MAX_RECONNECT_DELAY);
    peers.next_attempt = Instant::now() + peers.delay;

    #[cfg(not(target_arch = "wasm32"))]
    for peer in probe_peers(&mesh.probe_peers, &mesh.vault_id).await {
        let id = peer.id;
        mesh.pinned_peers.insert(id);
        if add_peer(mesh, peer) {
            // Peer restarted on a new port; drop stale neighbor and dial state so it syncs immediately.
            mesh.active_neighbors.remove(&id);
            mesh.synced_peers.remove(&id);
            mesh.in_flight.lock().unwrap().remove(&id);
        }
    }

    connect(mesh).await?;
    Ok(())
}

// support
fn spawn_selection_exchange(mesh: &Mesh, peer: EndpointAddr) {
    let peer_id = peer.id;
    if !mesh.in_flight.lock().unwrap().insert(peer_id) {
        return;
    }

    let endpoint = mesh.router.endpoint().clone();
    let protocol = sync_protocol(&mesh.vault_id);
    let selection = mesh.selection.clone();
    let sync_key = mesh.sync_key;
    let events = mesh.events_sender.clone();
    let in_flight = mesh.in_flight.clone();
    let sync_timeout = mesh.sync_timeout;
    let shutdown = mesh.shutdown.clone();

    task::spawn(async move {
        let exchange =
            exchange_selection(&endpoint, peer, &protocol, &selection, &sync_key, &events);
        let outcome = tokio::select! {
            _ = shutdown.cancelled() => {
                in_flight.lock().unwrap().remove(&peer_id);
                return;
            }
            result = time::timeout(sync_timeout, exchange) => match result {
                Ok(inner) => inner,
                Err(_) => Err(anyhow::anyhow!("peer sync timed out")),
            },
        };

        in_flight.lock().unwrap().remove(&peer_id);

        let result = outcome.map_err(|error| error.to_string());
        let _ = events.send(MeshEvent::Synced {
            peer: peer_id,
            result,
        });
    });
}

async fn exchange_selection(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    protocol: &str,
    selection: &Arc<StdMutex<SelectionState>>,
    sync_key: &[u8; 32],
    events: &mpsc::UnboundedSender<MeshEvent>,
) -> Result<()> {
    let peer_id = peer.id;
    let connection = endpoint.connect(peer, protocol.as_bytes()).await?;
    let (mut send, mut recv) = connection.open_bi().await?;

    let current = selection.lock().unwrap().advertised;
    write_selection(&mut send, current, sync_key).await?;
    let _ = send.finish();

    let incoming = read_selection(&mut recv, sync_key).await?;
    if let Some(incoming) = incoming {
        record_candidate(selection, incoming, events, Some(peer_id));
    }

    connection.close(0u32.into(), b"done");

    Ok(())
}

fn spawn_gossip_listener(
    mut receiver: GossipReceiver,
    selection: Arc<StdMutex<SelectionState>>,
    sync_key: [u8; 32],
    events: mpsc::UnboundedSender<MeshEvent>,
) -> JoinHandle<()> {
    task::spawn(async move {
        while let Some(event) = receiver.next().await {
            match event {
                Ok(GossipEvent::Received(message)) => {
                    let Some(incoming) = decode_selection(&message.content, &sync_key) else {
                        continue;
                    };

                    record_candidate(&selection, incoming, &events, Some(message.delivered_from));
                }
                Ok(GossipEvent::NeighborUp(peer)) => {
                    let _ = events.send(MeshEvent::NeighborUp(peer));
                }
                Ok(GossipEvent::NeighborDown(peer)) => {
                    let _ = events.send(MeshEvent::NeighborDown(peer));
                }
                Ok(GossipEvent::Lagged) => {
                    let _ = events.send(MeshEvent::GossipLagged);
                }
                _ => continue,
            }
        }

        let _ = events.send(MeshEvent::GossipLagged);
    })
}

fn record_candidate(
    state: &Arc<StdMutex<SelectionState>>,
    incoming: Selection,
    events: &mpsc::UnboundedSender<MeshEvent>,
    from: Option<EndpointId>,
) {
    let max_allowed = now_secs().saturating_add(MAX_VERSION_SKEW.as_secs());
    if incoming.admins_version > max_allowed || incoming.version > max_allowed {
        return;
    }

    let mut current = state.lock().unwrap();
    let best = current.candidate.or(current.advertised);
    let should_replace = match best {
        None => true,
        Some(existing) => is_newer(incoming, existing),
    };
    if !should_replace {
        return;
    }

    current.candidate = Some(incoming);
    drop(current);

    let _ = events.send(MeshEvent::Updated { from });
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock before UNIX_EPOCH")
        .as_secs()
}

fn is_newer(incoming: Selection, existing: Selection) -> bool {
    let incoming_order = (incoming.admins_version, incoming.version);
    let existing_order = (existing.admins_version, existing.version);

    if incoming_order != existing_order {
        return incoming_order > existing_order;
    }

    incoming.hash.as_bytes() > existing.hash.as_bytes()
}

fn encode_selection(selection: Selection, sync_key: &[u8; 32]) -> [u8; SELECTION_FRAME_BYTES] {
    let mut frame = [0u8; SELECTION_FRAME_BYTES];
    frame[..8].copy_from_slice(&selection.admins_version.to_be_bytes());
    frame[8..16].copy_from_slice(&selection.version.to_be_bytes());
    frame[16..SELECTION_BODY_BYTES].copy_from_slice(selection.hash.as_bytes());
    let mac = blake3::keyed_hash(sync_key, &frame[..SELECTION_BODY_BYTES]);
    frame[SELECTION_BODY_BYTES..].copy_from_slice(mac.as_bytes());
    frame
}

fn decode_selection(bytes: &[u8], sync_key: &[u8; 32]) -> Option<Selection> {
    if bytes.len() != SELECTION_FRAME_BYTES {
        return None;
    }

    let expected = blake3::keyed_hash(sync_key, &bytes[..SELECTION_BODY_BYTES]);
    let provided = blake3::Hash::from_bytes(bytes[SELECTION_BODY_BYTES..].try_into().unwrap());
    if expected != provided {
        return None;
    }

    let admins_version = u64::from_be_bytes(bytes[..8].try_into().unwrap());
    let version = u64::from_be_bytes(bytes[8..16].try_into().unwrap());
    let hash_bytes: [u8; 32] = bytes[16..SELECTION_BODY_BYTES].try_into().unwrap();
    let hash = Hash::from_bytes(hash_bytes);

    Some(Selection {
        admins_version,
        version,
        hash,
    })
}

async fn write_selection(
    stream: &mut SendStream,
    selection: Option<Selection>,
    sync_key: &[u8; 32],
) -> Result<()> {
    if let Some(selection) = selection {
        let frame = encode_selection(selection, sync_key);
        stream.write_all(&frame).await?;
    }

    Ok(())
}

async fn read_selection(stream: &mut RecvStream, sync_key: &[u8; 32]) -> Result<Option<Selection>> {
    let bytes = stream.read_to_end(SELECTION_FRAME_BYTES).await?;
    if bytes.is_empty() {
        return Ok(None);
    }

    let selection = decode_selection(&bytes, sync_key)
        .ok_or_else(|| anyhow::anyhow!("invalid or unauthenticated sync selection"))?;

    Ok(Some(selection))
}

async fn remote_address(endpoint: &Endpoint, id: EndpointId) -> EndpointAddr {
    let Some(info) = endpoint.remote_info(id).await else {
        return EndpointAddr::new(id);
    };
    let addresses = info.into_addrs().map(|address| address.into_addr());
    EndpointAddr::from_parts(id, addresses)
}

#[cfg(not(target_arch = "wasm32"))]
async fn bind_endpoint(
    key: SecretKey,
    config: &NetworkConfig,
    lookup: &MemoryLookup,
) -> Result<Endpoint> {
    let mut builder = Endpoint::builder(presets::N0)
        .secret_key(key)
        .relay_mode(config.relay.clone());

    if !config.dns {
        builder = builder.clear_address_lookup();
    }

    if !config.bind.is_empty() {
        builder = builder.clear_ip_transports();
        for address in &config.bind {
            builder = builder.bind_addr(*address)?;
        }
    }

    let endpoint = builder.address_lookup(lookup.clone()).bind().await?;
    Ok(endpoint)
}

#[cfg(target_arch = "wasm32")]
async fn bind_endpoint(
    key: SecretKey,
    config: &NetworkConfig,
    lookup: &MemoryLookup,
) -> Result<Endpoint> {
    ensure!(
        !matches!(config.relay, RelayMode::Disabled),
        "browser endpoints require an iroh relay"
    );

    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(key)
        .relay_mode(config.relay.clone())
        .address_lookup(lookup.clone())
        .bind()
        .await?;
    Ok(endpoint)
}

#[cfg(not(target_arch = "wasm32"))]
async fn discover_lan_peers(
    endpoint: &Endpoint,
    enabled: bool,
) -> Result<Pin<Box<dyn Stream<Item = EndpointAddr> + Send + Sync>>> {
    if !enabled {
        return Ok(Box::pin(n0_future::stream::pending()));
    }

    let mdns = MdnsAddressLookup::builder().build(endpoint.id())?;
    let events = mdns.subscribe().await;
    endpoint.address_lookup()?.add(mdns);

    let stream = events.filter_map(|event| match event {
        DiscoveryEvent::Discovered { endpoint_info, .. } => {
            Some(endpoint_info.into_endpoint_addr())
        }
        _ => None,
    });

    Ok(Box::pin(stream))
}

#[cfg(target_arch = "wasm32")]
async fn discover_lan_peers(
    _endpoint: &Endpoint,
    _enabled: bool,
) -> Result<Pin<Box<dyn Stream<Item = EndpointAddr>>>> {
    Ok(Box::pin(n0_future::stream::pending()))
}

#[cfg(not(target_arch = "wasm32"))]
async fn start_probe_responder(
    endpoint: &Endpoint,
    vault_id: &str,
    config: &NetworkConfig,
) -> Option<JoinHandle<()>> {
    if config.probe_port == 0 {
        return None;
    }

    let socket = bind_probe_socket(config).await?;
    let iroh_port = endpoint.bound_sockets().first()?.port();

    let mut expected = Vec::with_capacity(PROBE_REQUEST_PREFIX.len() + vault_id.len());
    expected.extend_from_slice(PROBE_REQUEST_PREFIX);
    expected.extend_from_slice(vault_id.as_bytes());

    let mut response = Vec::with_capacity(PROBE_RESPONSE_PREFIX.len() + 34);
    response.extend_from_slice(PROBE_RESPONSE_PREFIX);
    response.extend_from_slice(endpoint.id().as_bytes());
    response.extend_from_slice(&iroh_port.to_be_bytes());

    let task = task::spawn(async move {
        let mut buf = [0u8; 128];
        while let Ok((len, sender)) = socket.recv_from(&mut buf).await {
            if &buf[..len] == expected.as_slice() {
                let _ = socket.send_to(&response, sender).await;
            }
        }
    });

    Some(task)
}

#[cfg(not(target_arch = "wasm32"))]
async fn bind_probe_socket(config: &NetworkConfig) -> Option<UdpSocket> {
    if let Some(bound) = config.bind.first() {
        return UdpSocket::bind(SocketAddr::new(bound.ip(), config.probe_port))
            .await
            .ok();
    }

    if let Ok(socket) = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, config.probe_port)).await {
        return Some(socket);
    }

    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, config.probe_port))
        .await
        .ok()
}

#[cfg(not(target_arch = "wasm32"))]
async fn probe_peers(targets: &[SocketAddr], vault_id: &str) -> Vec<EndpointAddr> {
    if targets.is_empty() {
        return Vec::new();
    }

    let mut request = Vec::with_capacity(PROBE_REQUEST_PREFIX.len() + vault_id.len());
    request.extend_from_slice(PROBE_REQUEST_PREFIX);
    request.extend_from_slice(vault_id.as_bytes());

    let v4 = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok();
    let v6 = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).await.ok();

    for target in targets {
        let socket = match target {
            SocketAddr::V4(_) => v4.as_ref(),
            SocketAddr::V6(_) => v6.as_ref(),
        };
        if let Some(socket) = socket {
            let _ = socket.send_to(&request, target).await;
        }
    }

    let mut discovered = Vec::new();
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut buf_v4 = [0u8; 128];
    let mut buf_v6 = [0u8; 128];

    while discovered.len() < targets.len() {
        let reply = tokio::select! {
            _ = time::sleep_until(deadline) => break,
            Ok((len, sender)) = recv_optional(v4.as_ref(), &mut buf_v4) => {
                parse_probe_response(&buf_v4[..len], sender)
            }
            Ok((len, sender)) = recv_optional(v6.as_ref(), &mut buf_v6) => {
                parse_probe_response(&buf_v6[..len], sender)
            }
        };

        if let Some(peer) = reply {
            discovered.push(peer);
        }
    }

    discovered
}

#[cfg(not(target_arch = "wasm32"))]
async fn recv_optional(
    socket: Option<&UdpSocket>,
    buf: &mut [u8],
) -> std::io::Result<(usize, SocketAddr)> {
    match socket {
        Some(socket) => socket.recv_from(buf).await,
        None => std::future::pending().await,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_probe_response(packet: &[u8], sender: SocketAddr) -> Option<EndpointAddr> {
    let payload = packet.strip_prefix(PROBE_RESPONSE_PREFIX)?;
    if payload.len() != 34 {
        return None;
    }

    let id_bytes: [u8; 32] = payload[..32].try_into().ok()?;
    let id = EndpointId::from_bytes(&id_bytes).ok()?;
    let port = u16::from_be_bytes([payload[32], payload[33]]);
    let addr = EndpointAddr::new(id).with_ip_addr(SocketAddr::new(sender.ip(), port));

    Some(addr)
}
