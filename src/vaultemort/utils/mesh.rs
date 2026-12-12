use crate::{
    MeshTopic,
    utils::{identity, storage},
};
use anyhow::Result;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    address_lookup::MemoryLookup,
    endpoint::presets,
    protocol::{AcceptError, ProtocolHandler, Router},
};
use iroh_blobs::{
    BlobsProtocol, Hash,
    api::downloader::{Downloader, Shuffled},
    store::fs::FsStore,
};
use iroh_docs::{
    AuthorId, Capability,
    api::Doc,
    protocol::Docs,
    store::{DownloadPolicy, FilterKind},
};
use iroh_gossip::net::Gossip;
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::{Stream, StreamExt};
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    pin::Pin,
    time::Duration,
};
use tokio::{
    net::UdpSocket,
    sync::watch,
    task::JoinHandle,
    time::{self, Instant},
};

const VAULT_KEY: &[u8] = b"vault";
const PROBE_REQUEST_PREFIX: &[u8] = b"vaultemort:probe:v1:";
const PROBE_RESPONSE_PREFIX: &[u8] = b"vaultemort:peer:v1:";
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
pub const DEFAULT_PROBE_PORT: u16 = 11204;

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
            mdns: true,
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
    pub doc: Doc,
    author: AuthorId,
    vault_id: String,
    blobs: FsStore,
    downloader: Downloader,
    lookup: MemoryLookup,
    probe_peers: Vec<SocketAddr>,
    probe_task: Option<JoinHandle<()>>,
    pub discovery: Pin<Box<dyn Stream<Item = EndpointAddr> + Send + Sync>>,
    pub peers: BTreeMap<EndpointId, EndpointAddr>,
}

pub(crate) struct Peers {
    confirmed: BTreeMap<EndpointId, EndpointAddr>,
    next_attempt: Instant,
    delay: Duration,
    requested: Option<String>,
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
    directory: &Path,
    key: SecretKey,
    topic: &MeshTopic,
    config: &NetworkConfig,
) -> Result<Mesh> {
    let lookup = MemoryLookup::new();
    let endpoint = bind_endpoint(key, config, &lookup).await?;
    let discovery = discover_lan_peers(&endpoint, config.mdns).await?;

    let blobs = FsStore::load(directory.join("blobs")).await?;
    let gossip = Gossip::builder().spawn(endpoint.clone());
    let docs = Docs::persistent(directory.to_owned())
        .spawn(endpoint.clone(), (*blobs).clone(), gossip.clone())
        .await?;

    let author = identity::topic_author(topic);
    let namespace = identity::topic_namespace(topic);
    docs.author_import(author.clone()).await?;

    let doc = docs.import_namespace(Capability::Write(namespace)).await?;
    doc.set_download_policy(DownloadPolicy::NothingExcept(vec![FilterKind::Exact(
        VAULT_KEY.into(),
    )]))
    .await?;

    let vault_id = identity::topic_vault_id(topic);
    let probe_task = start_probe_responder(&endpoint, &vault_id, config).await;

    let downloader = blobs.downloader(&endpoint);
    let (accepted, revisions) = watch::channel(None);
    let router = Router::builder(endpoint)
        .accept(
            confirmation_protocol(&vault_id),
            AcceptedRevision(revisions),
        )
        .accept(iroh_blobs::ALPN, BlobsProtocol::new(&blobs, None))
        .accept(iroh_gossip::ALPN, gossip)
        .accept(iroh_docs::ALPN, docs)
        .spawn();

    Ok(Mesh {
        accepted,
        router,
        doc,
        author: author.id(),
        vault_id,
        blobs,
        downloader,
        discovery,
        lookup,
        probe_peers: config.probe_peers.clone(),
        probe_task,
        peers: BTreeMap::new(),
    })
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

pub(crate) fn wait_for_confirmation(
    mesh: &Mesh,
    peer_id: EndpointId,
    expected: Hash,
) -> impl Future<Output = Result<()>> + Send + 'static {
    let endpoint = mesh.router.endpoint().clone();
    let protocol = confirmation_protocol(&mesh.vault_id);
    async move {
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
    }
}

pub(crate) fn address(mesh: &Mesh) -> EndpointAddr {
    mesh.router.endpoint().addr()
}

pub(crate) fn add_peer(mesh: &mut Mesh, peer: EndpointAddr) {
    if peer.id == address(mesh).id {
        return;
    }

    let known = mesh
        .peers
        .entry(peer.id)
        .or_insert_with(|| EndpointAddr::new(peer.id));

    known.addrs.extend(peer.addrs);
    mesh.lookup.add_endpoint_info(known.clone());
}

pub(crate) async fn connect(mesh: &Mesh) -> Result<()> {
    let peers = mesh.peers.values().cloned().collect();
    mesh.doc.start_sync(peers).await?;
    Ok(())
}

pub(crate) async fn publish(mesh: &Mesh, bytes: Vec<u8>) -> Result<()> {
    mesh.doc.set_bytes(mesh.author, VAULT_KEY, bytes).await?;
    connect(mesh).await
}

pub(crate) async fn selected_hash(mesh: &Mesh) -> Result<Option<Hash>> {
    let entry = mesh.doc.get_exact(mesh.author, VAULT_KEY, false).await?;
    let hash = entry.map(|entry| entry.content_hash());
    Ok(hash)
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

pub(crate) fn recover(
    mesh: &Mesh,
    hash: Hash,
) -> impl Future<Output = Result<()>> + Send + 'static {
    let downloader = mesh.downloader.clone();
    let peers = mesh.peers.keys().copied().collect();

    async move {
        downloader.download(hash, Shuffled::new(peers)).await?;
        Ok(())
    }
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
                let _ = mesh.doc.start_sync(vec![peer]).await;
            }
        }
    }
}

pub(crate) async fn close(mesh: Mesh) -> Result<()> {
    if let Some(task) = mesh.probe_task {
        task.abort();
    }
    mesh.router.shutdown().await?;
    Ok(())
}

pub(crate) async fn load_peers(
    directory: &Path,
    mesh: &mut Mesh,
    bootstrap: &[EndpointAddr],
) -> Result<Peers> {
    let stored =
        storage::with_lock(directory, |replica| storage::read_private(replica, "peers")).await?;

    let confirmed: BTreeMap<EndpointId, EndpointAddr> = match stored {
        Some(peers) => serde_json::from_str(&peers)?,
        None => BTreeMap::new(),
    };

    for peer in confirmed.values().chain(bootstrap) {
        add_peer(mesh, peer.clone());
    }

    for peer in probe_peers(&mesh.probe_peers, &mesh.vault_id).await {
        add_peer(mesh, peer);
    }

    let delay = Duration::from_secs(1);
    Ok(Peers {
        confirmed,
        next_attempt: Instant::now() + delay,
        delay,
        requested: None,
    })
}

pub(crate) async fn remember_peer(
    peers: &mut Peers,
    directory: &Path,
    mesh: &mut Mesh,
    id: EndpointId,
) -> Result<()> {
    let address = remote_address(mesh.router.endpoint(), id).await;
    add_peer(mesh, address);
    let Some(peer) = mesh.peers.get(&id) else {
        return Ok(());
    };

    if peers.confirmed.get(&id) != Some(peer) {
        peers.confirmed.insert(id, peer.clone());
        let bytes = serde_json::to_vec(&peers.confirmed)?;
        storage::with_lock(directory, move |replica| {
            storage::write_private(replica, "peers", &bytes)
        })
        .await?;
    }

    Ok(())
}

pub(crate) async fn reconnect_if_due(
    peers: &mut Peers,
    directory: &Path,
    mesh: &mut Mesh,
) -> Result<bool> {
    let pending = storage::with_lock(directory, storage::pending_revision).await?;
    let new_publication = pending.is_some() && pending != peers.requested;
    let retry_due = Instant::now() >= peers.next_attempt;

    if !new_publication && !retry_due {
        return Ok(false);
    }

    let has_pending = pending.is_some();
    peers.requested = pending;

    if new_publication {
        peers.delay = Duration::from_secs(1);
    } else {
        peers.delay = (peers.delay * 2).min(Duration::from_secs(60));
    }

    peers.next_attempt = Instant::now() + peers.delay;

    if mesh.peers.is_empty() && !mesh.probe_peers.is_empty() {
        for peer in probe_peers(&mesh.probe_peers, &mesh.vault_id).await {
            add_peer(mesh, peer);
        }
    }

    connect(mesh).await?;
    Ok(has_pending)
}

// support
async fn remote_address(endpoint: &Endpoint, id: EndpointId) -> EndpointAddr {
    let Some(info) = endpoint.remote_info(id).await else {
        return EndpointAddr::new(id);
    };
    let addresses = info.into_addrs().map(|address| address.into_addr());
    EndpointAddr::from_parts(id, addresses)
}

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

    let task = tokio::spawn(async move {
        let mut buf = [0u8; 128];
        while let Ok((len, sender)) = socket.recv_from(&mut buf).await {
            if &buf[..len] == expected.as_slice() {
                let _ = socket.send_to(&response, sender).await;
            }
        }
    });

    Some(task)
}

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

async fn recv_optional(
    socket: Option<&UdpSocket>,
    buf: &mut [u8],
) -> std::io::Result<(usize, SocketAddr)> {
    match socket {
        Some(socket) => socket.recv_from(buf).await,
        None => std::future::pending().await,
    }
}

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
