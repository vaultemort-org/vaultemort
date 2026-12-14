use super::*;
use crate::test_support::{TestVault, enroll, new_signer, publish, root};

async fn open_mesh(topic: &MeshTopic) -> anyhow::Result<Mesh> {
    let config = NetworkConfig {
        mdns: false,
        dns: false,
        relay: RelayMode::Disabled,
        bind: vec!["127.0.0.1:0".parse()?],
        ..NetworkConfig::default()
    };
    net::open(SecretKey::generate(), topic, &config).await
}

async fn select_without_content(
    mesh: &Mesh,
    topic: &MeshTopic,
    bytes: &[u8],
) -> anyhow::Result<Hash> {
    let hash = Hash::new(bytes);
    mesh.doc
        .set_hash(
            identity::topic_author(topic).id(),
            b"vault".as_slice(),
            hash,
            bytes.len() as u64,
        )
        .await?;
    assert!(net::content(mesh, hash).await.is_none());
    Ok(hash)
}

#[tokio::test]
async fn broadcasts_the_committed_encoding_even_if_the_selected_content_is_equivalent()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root(dir.path());
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;
    publish(&root, vec![]).await;
    let local = fs::read(dir.path().join("vaultemort.json"))?;
    let different_encoding =
        serde_json::to_vec_pretty(&serde_json::from_slice::<crate::SignedVault>(&local)?)?;
    assert_ne!(Hash::new(&local), Hash::new(&different_encoding));

    let reader = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(&reader.topic).await?;
    net::publish(&mesh, different_encoding).await?;
    assert!(publish_newer_local_vault(&storage, &reader, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(Hash::new(&local)));
    net::close(mesh).await
}

#[tokio::test]
async fn restores_a_missing_document_entry_from_an_already_announced_revision() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = root(dir.path());
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;
    let local = fs::read(dir.path().join("vaultemort.json"))?;

    let reader = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(&reader.topic).await?;
    assert_eq!(net::selected_hash(&mesh).await?, None);
    assert!(publish_newer_local_vault(&storage, &reader, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(Hash::new(&local)));
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_session_publishes_only_the_latest_of_several_offline_edits() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root(dir.path());
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;
    publish(&root, vec![Operation::Set("/KEY".into(), "old".into())]).await;
    publish(&root, vec![Operation::Set("/KEY".into(), "new".into())]).await;
    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(&member.topic).await?;

    assert!(publish_newer_local_vault(&storage, &member, &mesh).await?);

    let selected = net::selected_hash(&mesh)
        .await?
        .expect("the new publication");
    let local = fs::read(&root.vault_file)?;
    assert_eq!(net::content(&mesh, selected).await, Some(local));
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waits_for_the_selected_authorization_even_after_later_local_edits() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root(&dir.path().join("local"));
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;

    let member = identity::parse_token(root.token.as_deref())?;
    let peer = TestVault {
        vault_file: dir.path().join("peer").join("vaultemort.json"),
        ..root.clone()
    };
    let base = fs::read(&root.vault_file)?;
    assert!(accept_publication(&Storage::file(&peer.vault_file), &member, &base, |_| {}).await?);
    let extra_admin = new_signer(&peer).id;
    enroll(&peer, &extra_admin).await;
    let updated_admins = fs::read(&peer.vault_file)?;
    let mesh = open_mesh(&member.topic).await?;
    let selected = select_without_content(&mesh, &member.topic, &updated_admins).await?;

    publish(&root, vec![]).await;
    publish(&root, vec![Operation::Set("/KEY".into(), "new".into())]).await;
    assert!(!publish_newer_local_vault(&storage, &member, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(selected));

    net::restore_content(&mesh, &updated_admins).await?;
    assert!(!publish_newer_local_vault(&storage, &member, &mesh).await?);

    let mut tracker = PublicationTracker::default();
    assert_eq!(
        check_selected(&mut tracker, &storage, &member, &mesh, |_| {}).await?,
        Some(selected)
    );
    assert_eq!(fs::read(&root.vault_file)?, updated_admins);
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restores_the_accepted_blob_without_republishing_the_entry() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root(dir.path());
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;
    let local = fs::read(&root.vault_file)?;

    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(&member.topic).await?;
    let selected = select_without_content(&mesh, &member.topic, &local).await?;

    assert!(!publish_newer_local_vault(&storage, &member, &mesh).await?);
    assert_eq!(net::content(&mesh, selected).await, Some(local));
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_announced_newer_vault_is_republished_over_an_older_selection() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root(dir.path());
    let storage = Storage::file(&root.vault_file);
    publish(&root, vec![]).await;
    let older = fs::read(&root.vault_file)?;
    publish(&root, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
    let newer = fs::read(&root.vault_file)?;

    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(&member.topic).await?;
    net::publish(&mesh, older).await?;

    assert!(publish_newer_local_vault(&storage, &member, &mesh).await?);

    let selected = net::selected_hash(&mesh)
        .await?
        .expect("the republished vault");
    assert_eq!(net::content(&mesh, selected).await, Some(newer));
    net::close(mesh).await
}

#[tokio::test]
async fn one_shot_sync_requires_a_matching_peer_hash_when_document_sync_fails() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let owner = root(&dir.path().join("owner"));
    let storage = Storage::file(&owner.vault_file);
    let publication = publish(&owner, vec![]).await;
    let member = identity::parse_token(owner.token.as_deref())?;
    let mut network = owner.network;
    let (peer, accepted) = net::confirmation_only_peer(&member.topic, &network).await?;
    network.peers = vec![peer.endpoint().addr()];
    network.check_timeout = Duration::from_secs(3);
    let agent = open_agent(&storage, &member, Schedule::Once, network).await?;
    let shutdown = CancellationToken::new();

    accepted.send_replace(Some(Hash::new(b"other")));
    let error = sync_once(&storage, &agent, &shutdown, &|_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("check deadline"));

    accepted.send_replace(Some(publication.hash));
    let (tx, mut events) = mpsc::unbounded_channel();
    sync_once(&storage, &agent, &shutdown, &|event| {
        tx.send(event).unwrap();
    })
    .await?;
    let events: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
    assert!(events.iter().any(|event| matches!(event, AgentEvent::Retry(reason) if reason.contains("unable to synchronize"))));
    assert!(
        matches!(events.as_slice(), [.., AgentEvent::Synced(id), AgentEvent::Verified] if *id == peer.endpoint().id())
    );
    peer.shutdown().await?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[tokio::test]
async fn startup_waits_for_a_short_broadcast_but_rejects_another_agent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let owner = root(dir.path());
    let storage = Storage::file(&owner.vault_file);
    let member = identity::parse_token(owner.token.as_deref())?;
    let broadcast = storage::with_lock(&storage, |replica| {
        storage::try_lease(replica, LeaseKind::Broadcast)
    })
    .await?
    .unwrap();

    let agent = open_agent(&storage, &member, Schedule::Live, owner.network.clone());
    tokio::pin!(agent);
    assert!(
        time::timeout(Duration::from_millis(100), &mut agent)
            .await
            .is_err()
    );
    drop(broadcast);
    let _running = time::timeout(Duration::from_secs(2), agent).await??;

    let second = open_agent(&storage, &member, Schedule::Live, owner.network).await;
    assert_eq!(
        crate::test_support::rejection(second),
        Rejection::AgentRunning
    );
    Ok(())
}
