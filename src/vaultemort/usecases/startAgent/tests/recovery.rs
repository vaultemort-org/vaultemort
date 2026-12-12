use super::*;
use anyhow::Context;
use iroh_docs::engine::LiveEvent;
use n0_future::StreamExt;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retrieves_a_missing_blob_after_restart_without_a_new_document_entry() -> Result<()> {
    let dir = tempdir()?;
    let writer = root(&dir.path().join("writer"));
    publish(&writer, vec![]).await;
    let owner = identity::parse_token(writer.token.as_deref())?;
    let bytes = fs::read(writer.directory.join("vaultemort.json"))?;
    let reader = TestVault {
        directory: dir.path().join("reader"),
        ..writer
    };

    let (router, doc, blobs) = serve_topic(&owner.topic).await?;
    doc.set_hash(
        identity::topic_author(&owner.topic).id(),
        b"vault".as_slice(),
        Hash::new(&bytes),
        bytes.len() as u64,
    )
    .await?;
    doc.start_sync(vec![]).await?;

    let first_stop = CancellationToken::new();
    let first = start_replica(
        reader.clone(),
        first_stop.clone(),
        vec![router.endpoint().addr()],
    );
    timeout(Duration::from_secs(30), async {
        while !reader.directory.join(".vaultemort/peers").exists() {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("first sync did not persist the peer address")?;
    let active = reader.directory.join("vaultemort.json");
    assert!(!active.exists());
    first_stop.cancel();
    assert!(matches!(first.await?, Ok(0)));

    let _blob = blobs.add_slice(&bytes).await?;
    let second_stop = CancellationToken::new();
    let second = start_replica(reader.clone(), second_stop.clone(), vec![]);
    timeout(Duration::from_secs(30), async {
        while !active.exists() {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("restarted replica did not recover the missing blob")?;
    assert_eq!(fs::read(active)?, bytes);
    second_stop.cancel();
    assert!(matches!(second.await?, Ok(0)));
    router.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_returning_publisher_cannot_replace_a_newer_selected_publication() -> Result<()> {
    let dir = tempdir()?;
    let owner = root(&dir.path().join("owner"));
    publish(&owner, vec![]).await;
    let member = identity::parse_token(owner.token.as_deref())?;
    let file = owner.directory.join("vaultemort.json");
    let offline = TestVault {
        directory: dir.path().join("offline"),
        ..owner.clone()
    };
    let initial = fs::read(&file)?;
    assert!(accept_publication(&offline.directory, &member, &initial, |_| {}).await?);
    publish_pending(
        &offline,
        vec![Operation::Set("/KEY".into(), "stale".into())],
    )
    .await;
    publish(&owner, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
    let extra_admin = new_signer(&owner).id;
    enroll(&owner, &extra_admin).await;
    let newer = fs::read(file)?;
    let (router, doc, _blobs) = serve_topic(&member.topic).await?;
    let selected = doc
        .set_bytes(
            identity::topic_author(&member.topic).id(),
            b"vault".as_slice(),
            newer.clone(),
        )
        .await?;
    doc.start_sync(vec![]).await?;
    let stop = CancellationToken::new();
    let agent = start_replica(
        offline.clone(),
        stop.clone(),
        vec![router.endpoint().addr()],
    );
    timeout(Duration::from_secs(15), async {
        while fs::read(offline.directory.join("vaultemort.json"))
            .ok()
            .as_ref()
            != Some(&newer)
        {
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await?;
    stop.cancel();
    assert!(matches!(agent.await?, Ok(0)));
    assert_eq!(
        doc.get_exact(identity::topic_author(&member.topic).id(), b"vault", false)
            .await?
            .unwrap()
            .content_hash(),
        selected
    );
    router.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standalone_command_offers_its_entry_and_blob_to_a_reachable_peer() -> Result<()> {
    let dir = tempdir()?;
    let mut writer = root(dir.path());
    publish(&writer, vec![]).await;
    let owner = identity::parse_token(writer.token.as_deref())?;
    let (router, doc, blobs) = serve_topic(&owner.topic).await?;
    let mut events = doc.subscribe().await?;
    doc.start_sync(vec![]).await?;
    writer.network.peers = vec![router.endpoint().addr()];
    publish(&writer, vec![]).await;
    let local = fs::read(dir.path().join("vaultemort.json"))?;
    let hash = Hash::new(&local);

    timeout(Duration::from_secs(5), async {
        loop {
            let event = events.next().await.context("peer event stream closed")??;
            if let LiveEvent::InsertRemote { entry, .. } = event {
                assert_eq!(
                    entry.content_hash(),
                    hash,
                    "first offer must be the committed revision"
                );
                break;
            }
        }

        loop {
            if let Ok(bytes) = blobs.get_bytes(hash).await {
                assert_eq!(bytes.as_ref(), local);
                return Ok::<(), anyhow::Error>(());
            }

            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .context("peer did not receive the committed entry and blob")??;
    router.shutdown().await?;
    Ok(())
}

// support
async fn serve_topic(topic: &MeshTopic) -> Result<(Router, Doc, MemStore)> {
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?
        .bind()
        .await?;
    let blobs = MemStore::default();
    let gossip = Gossip::builder().spawn(endpoint.clone());
    let docs = Docs::memory()
        .spawn(endpoint.clone(), (*blobs).clone(), gossip.clone())
        .await?;
    docs.author_import(identity::topic_author(topic)).await?;
    let doc = docs
        .import_namespace(Capability::Write(identity::topic_namespace(topic)))
        .await?;
    let router = Router::builder(endpoint.clone())
        .accept(BLOBS_ALPN, BlobsProtocol::new(&blobs, None))
        .accept(GOSSIP_ALPN, gossip)
        .accept(DOCS_ALPN, docs)
        .spawn();
    Ok((router, doc, blobs))
}

fn start_replica(
    reader: TestVault,
    stop: CancellationToken,
    peers: Vec<EndpointAddr>,
) -> JoinHandle<UsecaseResult> {
    let network = NetworkConfig {
        relay: RelayMode::Disabled,
        dns: false,
        mdns: false,
        peers,
        ..NetworkConfig::default()
    };
    spawn(async move {
        start_agent_usecase(RawParams {
            directory: reader.directory,
            token: reader.token,
            network,
            shutdown: stop,
            report: |event| eprintln!("replica: {event:?}"),
            sync: SyncMode::Live,
            interval: None,
            prefix: None,
            command: Vec::new(),
        })
        .await
    })
}
