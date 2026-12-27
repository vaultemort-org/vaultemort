use crate::{
    NetworkConfig,
    utils::{identity, mesh},
};
use iroh::{RelayMode, SecretKey};
use std::time::Duration;

#[tokio::test]
async fn two_endpoints_synchronize_a_vault_over_a_shared_mesh_topic() {
    let topic = identity::generate_topic();
    let config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        peers: Vec::new(),
        probe_port: 0,
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };

    let publisher_key = SecretKey::generate();
    let subscriber_key = SecretKey::generate();
    let publisher = mesh::open(publisher_key.clone(), &topic, &config)
        .await
        .unwrap();
    let mut subscriber = mesh::open(subscriber_key.clone(), &topic, &config)
        .await
        .unwrap();

    assert_eq!(mesh::address(&publisher).id, publisher_key.public());
    assert_eq!(mesh::address(&subscriber).id, subscriber_key.public());

    mesh::publish(&publisher, 1, 1, b"payload".to_vec())
        .await
        .unwrap();
    mesh::add_peer(&mut subscriber, mesh::address(&publisher));
    mesh::connect(&subscriber).await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(selected) = mesh::selected(&subscriber) {
                mesh::recover(&subscriber, selected.hash).await.unwrap();
                if let Some(bytes) = mesh::content(&subscriber, selected.hash).await {
                    assert_eq!(bytes, b"payload");
                    break;
                }
            }
            let _ = subscriber.events.recv().await;
        }
    })
    .await
    .unwrap();

    let expected = iroh_blobs::Hash::new(b"payload");
    publisher
        .accepted
        .send_replace(Some(iroh_blobs::Hash::new(b"older")));
    let confirmation = mesh::wait_for_confirmation(&subscriber, publisher_key.public(), expected);
    tokio::pin!(confirmation);
    assert!(
        tokio::time::timeout(Duration::from_millis(250), &mut confirmation)
            .await
            .is_err()
    );
    publisher.accepted.send_replace(Some(expected));
    tokio::time::timeout(Duration::from_secs(5), confirmation)
        .await
        .unwrap()
        .unwrap();

    mesh::close(publisher).await.unwrap();
    mesh::close(subscriber).await.unwrap();
}

#[test]
fn bootstrap_peers_include_root_and_token_peers_when_discovery_or_relay_is_enabled() {
    let root = SecretKey::generate().public();
    let peer_a = SecretKey::generate().public();
    let peer_b = SecretKey::generate().public();
    let default_config = NetworkConfig::default();
    let peers = mesh::bootstrap_peers(&default_config, root, &[peer_a, peer_b]);
    assert!(peers.iter().any(|peer| peer.id == root));
    assert!(peers.iter().any(|peer| peer.id == peer_a));
    assert!(peers.iter().any(|peer| peer.id == peer_b));

    let offline = NetworkConfig {
        dns: false,
        relay: RelayMode::Disabled,
        ..Default::default()
    };
    assert!(mesh::bootstrap_peers(&offline, root, &[peer_a]).is_empty());
}

#[tokio::test]
async fn udp_probe_discovers_same_vault_peer_by_ip_and_ignores_other_vaults() {
    let probe_socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let probe_port = probe_socket.local_addr().unwrap().port();
    drop(probe_socket);

    let topic = identity::generate_topic();
    let other_topic = identity::generate_topic();

    let seed_config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port,
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let seed_key = SecretKey::generate();
    let seed = mesh::open(seed_key.clone(), &topic, &seed_config)
        .await
        .unwrap();

    let probe_target = std::net::SocketAddr::new("127.0.0.1".parse().unwrap(), probe_port);
    let client_config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port: 0,
        probe_peers: vec![probe_target],
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };

    let mut client = mesh::open(SecretKey::generate(), &topic, &client_config)
        .await
        .unwrap();
    mesh::load_peers(&mut client, &[]).await;
    assert!(client.peers.contains_key(&seed_key.public()));

    let mut foreign = mesh::open(SecretKey::generate(), &other_topic, &client_config)
        .await
        .unwrap();
    mesh::load_peers(&mut foreign, &[]).await;
    assert!(foreign.peers.is_empty());

    mesh::close(foreign).await.unwrap();
    mesh::close(client).await.unwrap();
    mesh::close(seed).await.unwrap();
}

#[tokio::test]
async fn udp_probe_rediscovers_a_peer_that_restarts_on_a_new_port() {
    let probe_socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let probe_port = probe_socket.local_addr().unwrap().port();
    drop(probe_socket);

    let topic = identity::generate_topic();
    let seed_config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port,
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let seed_key = SecretKey::generate();
    let seed = mesh::open(seed_key.clone(), &topic, &seed_config)
        .await
        .unwrap();

    let probe_target = std::net::SocketAddr::new("127.0.0.1".parse().unwrap(), probe_port);
    let client_config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port: 0,
        probe_peers: vec![probe_target],
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };

    let mut client = mesh::open(SecretKey::generate(), &topic, &client_config)
        .await
        .unwrap();
    let mut peers = mesh::load_peers(&mut client, &[]).await;
    assert!(client.peers.contains_key(&seed_key.public()));

    mesh::close(seed).await.unwrap();

    let restarted = mesh::open(seed_key.clone(), &topic, &seed_config)
        .await
        .unwrap();
    mesh::publish(&restarted, 2, 2, b"restarted".to_vec())
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(1100)).await;
    mesh::reconnect_if_due(&mut peers, &mut client)
        .await
        .unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(selected) = mesh::selected(&client) {
                mesh::recover(&client, selected.hash).await.unwrap();
                if let Some(bytes) = mesh::content(&client, selected.hash).await {
                    assert_eq!(bytes, b"restarted");
                    break;
                }
            }
            let _ = client.events.recv().await;
        }
    })
    .await
    .unwrap();

    mesh::close(client).await.unwrap();
    mesh::close(restarted).await.unwrap();
}

#[tokio::test]
async fn older_candidate_does_not_replace_newer_pending_candidate() {
    let topic = identity::generate_topic();
    let config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port: 0,
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };

    let mesh = mesh::open(SecretKey::generate(), &topic, &config)
        .await
        .unwrap();
    let base = iroh_blobs::Hash::new(b"v1");
    let older = iroh_blobs::Hash::new(b"v2");
    let newer = iroh_blobs::Hash::new(b"v3");

    mesh::advertise(&mesh, 10, 10, base);
    mesh::offer_candidate(&mesh, 10, 12, newer);
    mesh::offer_candidate(&mesh, 10, 11, older);

    assert_eq!(mesh::selected(&mesh).map(|entry| entry.hash), Some(newer));

    mesh::close(mesh).await.unwrap();
}

#[tokio::test]
async fn forgets_unpinned_offline_peers_after_repeated_failures_and_resets_when_seen_again() {
    let topic = identity::generate_topic();
    let config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port: 0,
        check_timeout: Duration::from_secs(5),
        ..Default::default()
    };

    let mut mesh = mesh::open(SecretKey::generate(), &topic, &config)
        .await
        .unwrap();
    let bootstrap = iroh::EndpointAddr::new(SecretKey::generate().public());
    let ephemeral = iroh::EndpointAddr::new(SecretKey::generate().public())
        .with_ip_addr("127.0.0.1:12345".parse().unwrap());
    let active = iroh::EndpointAddr::new(SecretKey::generate().public());

    mesh::load_peers(&mut mesh, std::slice::from_ref(&bootstrap)).await;
    mesh::add_peer(&mut mesh, ephemeral.clone());
    mesh::add_peer(&mut mesh, active.clone());
    mesh.active_neighbors.insert(active.id);

    for _ in 0..5 {
        mesh::record_sync_failure(&mut mesh, ephemeral.id);
    }
    assert!(mesh.peers.contains_key(&ephemeral.id));

    mesh::add_peer(&mut mesh, ephemeral.clone());
    for _ in 0..5 {
        mesh::record_sync_failure(&mut mesh, ephemeral.id);
    }
    assert!(mesh.peers.contains_key(&ephemeral.id));

    mesh::record_sync_failure(&mut mesh, ephemeral.id);
    assert!(!mesh.peers.contains_key(&ephemeral.id));
    assert!(mesh.lookup.get_endpoint_info(ephemeral.id).is_none());

    for _ in 0..10 {
        mesh::record_sync_failure(&mut mesh, bootstrap.id);
        mesh::record_sync_failure(&mut mesh, active.id);
    }
    assert!(mesh.peers.contains_key(&bootstrap.id));
    assert!(mesh.peers.contains_key(&active.id));

    mesh::close(mesh).await.unwrap();
}

#[tokio::test]
async fn reconnect_skips_synced_active_neighbors_and_retries_unsynced_or_disconnected_ones() {
    let topic = identity::generate_topic();
    let config = NetworkConfig {
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        relay: RelayMode::Disabled,
        mdns: false,
        dns: false,
        probe_port: 0,
        check_timeout: Duration::from_millis(200),
        ..Default::default()
    };

    let mut mesh = mesh::open(SecretKey::generate(), &topic, &config)
        .await
        .unwrap();
    let peer = iroh::EndpointAddr::new(SecretKey::generate().public());
    let mut peers = mesh::load_peers(&mut mesh, std::slice::from_ref(&peer)).await;
    mesh.active_neighbors.insert(peer.id);
    mesh.synced_peers.insert(peer.id);

    peers.next_attempt = n0_future::time::Instant::now();
    mesh::reconnect_if_due(&mut peers, &mut mesh).await.unwrap();
    let active_event = tokio::time::timeout(Duration::from_millis(300), mesh.events.recv()).await;
    assert!(active_event.is_err());

    mesh.synced_peers.remove(&peer.id);
    peers.next_attempt = n0_future::time::Instant::now();
    mesh::reconnect_if_due(&mut peers, &mut mesh).await.unwrap();
    let unsynced_event = tokio::time::timeout(Duration::from_secs(2), mesh.events.recv())
        .await
        .unwrap();
    assert!(
        matches!(unsynced_event, Some(mesh::MeshEvent::Synced { peer: id, .. }) if id == peer.id)
    );

    mesh.active_neighbors.remove(&peer.id);
    peers.next_attempt = n0_future::time::Instant::now();
    mesh::reconnect_if_due(&mut peers, &mut mesh).await.unwrap();
    let retry_event = tokio::time::timeout(Duration::from_secs(2), mesh.events.recv())
        .await
        .unwrap();
    assert!(matches!(retry_event, Some(mesh::MeshEvent::Synced { peer: id, .. }) if id == peer.id));

    mesh::close(mesh).await.unwrap();
}
