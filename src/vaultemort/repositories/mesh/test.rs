use super::*;
use crate::test_support::{TestVault, enroll, new_signer, publish, publish_pending, root};

async fn open_mesh(directory: &Path, topic: &MeshTopic) -> anyhow::Result<Mesh> {
    let config = NetworkConfig {
        mdns: false,
        dns: false,
        relay: RelayMode::Disabled,
        bind: vec!["127.0.0.1:0".parse()?],
        ..NetworkConfig::default()
    };
    net::open(directory, SecretKey::generate(), topic, &config).await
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
    let mesh_dir = tempfile::tempdir()?;
    let root = root(dir.path());
    publish(&root, vec![]).await;
    publish_pending(&root, vec![]).await;
    let local = fs::read(dir.path().join("vaultemort.json"))?;
    let different_encoding =
        serde_json::to_vec_pretty(&serde_json::from_slice::<crate::SignedVault>(&local)?)?;
    assert_ne!(Hash::new(&local), Hash::new(&different_encoding));

    let reader = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(mesh_dir.path(), &reader.topic).await?;
    net::publish(&mesh, different_encoding).await?;
    assert!(publish_newer_local_vault(&root.directory, &reader, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(Hash::new(&local)));
    assert!(storage::pending_revision(&storage::lock(&root.directory)?)?.is_none());
    net::close(mesh).await
}

#[tokio::test]
async fn restores_a_missing_document_entry_from_an_already_announced_revision() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let mesh_dir = tempfile::tempdir()?;
    let root = root(dir.path());
    publish(&root, vec![]).await;
    let local = fs::read(dir.path().join("vaultemort.json"))?;

    let reader = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(mesh_dir.path(), &reader.topic).await?;
    assert!(storage::pending_revision(&storage::lock(&root.directory)?)?.is_none());
    assert_eq!(net::selected_hash(&mesh).await?, None);
    assert!(publish_newer_local_vault(&root.directory, &reader, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(Hash::new(&local)));
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovers_the_signed_base_across_multiple_unannounced_edits() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mesh_dir = tempfile::tempdir()?;
    let root = root(dir.path());
    publish(&root, vec![]).await;

    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(mesh_dir.path(), &member.topic).await?;

    let base = fs::read(root.directory.join("vaultemort.json"))?;
    let missing = select_without_content(&mesh, &member.topic, &base).await?;
    publish_pending(&root, vec![]).await;
    publish_pending(&root, vec![Operation::Set("/KEY".into(), "new".into())]).await;

    assert!(publish_newer_local_vault(&root.directory, &member, &mesh).await?);

    let selected = net::selected_hash(&mesh)
        .await?
        .expect("the new publication");
    assert_ne!(selected, missing);
    assert_eq!(net::content(&mesh, missing).await, Some(base));
    let local = fs::read(root.directory.join("vaultemort.json"))?;
    assert_eq!(net::content(&mesh, selected).await, Some(local));
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waits_for_the_selected_authorization_even_after_later_local_edits() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mesh_dir = tempfile::tempdir()?;
    let root = root(&dir.path().join("local"));
    publish(&root, vec![]).await;

    let member = identity::parse_token(root.token.as_deref())?;
    let peer = TestVault {
        directory: dir.path().join("peer"),
        ..root.clone()
    };
    let base = fs::read(root.directory.join("vaultemort.json"))?;
    assert!(accept_publication(&peer.directory, &member, &base, |_| {}).await?);
    let extra_admin = new_signer(&peer).id;
    enroll(&peer, &extra_admin).await;
    let updated_admins = fs::read(peer.directory.join("vaultemort.json"))?;
    let mesh = open_mesh(mesh_dir.path(), &member.topic).await?;
    let selected = select_without_content(&mesh, &member.topic, &updated_admins).await?;

    publish_pending(&root, vec![]).await;
    publish_pending(&root, vec![Operation::Set("/KEY".into(), "new".into())]).await;
    assert!(!publish_newer_local_vault(&root.directory, &member, &mesh).await?);
    assert_eq!(net::selected_hash(&mesh).await?, Some(selected));
    assert!(storage::pending_revision(&storage::lock(&root.directory)?)?.is_some());

    storage::write_private(
        &storage::lock(&root.directory)?,
        "publication-base",
        &[0xff],
    )?;
    assert!(!publish_newer_local_vault(&root.directory, &member, &mesh).await?);
    net::restore_content(&mesh, &updated_admins).await?;
    assert!(!publish_newer_local_vault(&root.directory, &member, &mesh).await?);

    let mut tracker = PublicationTracker::default();
    assert_eq!(
        check_selected(&mut tracker, &root.directory, &member, &mesh, |_| {}).await?,
        Some(selected)
    );
    assert_eq!(
        fs::read(root.directory.join("vaultemort.json"))?,
        updated_admins
    );
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restores_the_accepted_blob_without_republishing_the_entry() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mesh_dir = tempfile::tempdir()?;
    let root = root(dir.path());
    publish(&root, vec![]).await;
    let local = fs::read(root.directory.join("vaultemort.json"))?;

    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(mesh_dir.path(), &member.topic).await?;
    let selected = select_without_content(&mesh, &member.topic, &local).await?;

    assert!(!publish_newer_local_vault(&root.directory, &member, &mesh).await?);
    assert_eq!(net::content(&mesh, selected).await, Some(local));
    assert!(storage::pending_revision(&storage::lock(&root.directory)?)?.is_none());
    net::close(mesh).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_announced_newer_vault_is_republished_over_an_older_selection() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mesh_dir = tempfile::tempdir()?;
    let root = root(dir.path());
    publish(&root, vec![]).await;
    let older = fs::read(root.directory.join("vaultemort.json"))?;
    publish(&root, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
    let newer = fs::read(root.directory.join("vaultemort.json"))?;

    assert!(storage::pending_revision(&storage::lock(&root.directory)?)?.is_none());

    let member = identity::parse_token(root.token.as_deref())?;
    let mesh = open_mesh(mesh_dir.path(), &member.topic).await?;
    net::publish(&mesh, older).await?;

    assert!(publish_newer_local_vault(&root.directory, &member, &mesh).await?);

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
    let publication = publish(&owner, vec![]).await;
    let member = identity::parse_token(owner.token.as_deref())?;
    let mut network = owner.network;
    let (peer, accepted) = net::confirmation_only_peer(&member.topic, &network).await?;
    network.peers = vec![peer.endpoint().addr()];
    network.check_timeout = Duration::from_secs(3);
    let agent = open_agent(&owner.directory, &member, Schedule::Once, network).await?;
    let shutdown = CancellationToken::new();

    accepted.send_replace(Some(Hash::new(b"other")));
    let error = sync_once(&owner.directory, &agent, &shutdown, &|_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("check deadline"));

    accepted.send_replace(Some(publication.hash));
    let (tx, mut events) = mpsc::unbounded_channel();
    sync_once(&owner.directory, &agent, &shutdown, &|event| {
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
