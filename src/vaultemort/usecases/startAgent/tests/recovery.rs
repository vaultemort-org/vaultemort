use super::*;

mod when_restarting_with_a_missing_blob {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_recovers_without_a_new_entry() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(&dir.path().join("writer"));
        publish(&writer, vec![]).await;
        let owner = identity::parse_token(writer.token.as_deref())?;
        let bytes = fs::read(&writer.vault_file)?;
        let reader = TestVault {
            vault_file: dir.path().join("reader").join("vaultemort.json"),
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
        let _cancel_first = first_stop.clone().drop_guard();
        let first = start_with_missing_blob(&reader, &first_stop, &router).await?;
        let active = reader.vault_file.clone();
        assert!(!active.exists());
        first_stop.cancel();
        assert_eq!(first.await??, 0);

        let _blob = blobs.add_slice(&bytes).await?;
        let second_stop = CancellationToken::new();
        let _cancel_second = second_stop.clone().drop_guard();
        let second = start_replica(&reader, &second_stop, &router);

        timeout(Duration::from_secs(30), async {
            while !active.exists() {
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .context("restarted replica did not recover the missing blob")?;
        assert_eq!(fs::read(active)?, bytes);
        second_stop.cancel();
        assert_eq!(second.await??, 0);
        router.shutdown().await?;
        Ok(())
    }
}

mod when_a_publisher_returns {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_preserves_the_newer_selection() -> Result<()> {
        let dir = tempdir()?;
        let owner = root(&dir.path().join("owner"));
        publish(&owner, vec![]).await;
        let member = identity::parse_token(owner.token.as_deref())?;
        let file = owner.vault_file.clone();
        let offline = TestVault {
            vault_file: dir.path().join("offline").join("vaultemort.json"),
            ..owner.clone()
        };
        let initial = fs::read(&file)?;
        assert!(
            accept_publication(
                &Storage::file(&offline.vault_file),
                &member,
                &initial,
                |_| {}
            )
            .await?
        );
        publish(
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
        let agent = start_replica(&offline, &stop, &router);
        timeout(Duration::from_secs(15), async {
            while fs::read(&offline.vault_file).ok().as_ref() != Some(&newer) {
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
}

mod when_publishing_without_an_agent {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_offers_the_entry_and_blob_to_a_reachable_peer() -> Result<()> {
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
}

mod when_a_peer_is_missing_its_selected_blob {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_retries_the_local_edit_after_the_blob_arrives() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(dir.path());
        let owner = identity::parse_token(writer.token.as_deref())?;
        let author = identity::topic_author(&owner.topic).id();
        let original = publish(&writer, vec![]).await;
        let bytes = fs::read(&writer.vault_file)?;
        let (router, doc, blobs) = serve_topic(&owner.topic).await?;
        doc.set_hash(
            author,
            b"vault".as_slice(),
            original.hash,
            bytes.len() as u64,
        )
        .await?;
        doc.start_sync(vec![]).await?;

        let edit = publish(
            &writer,
            vec![Operation::Set("/KEY".into(), "updated".into())],
        )
        .await;
        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();

        let agent = start_with_missing_blob(&writer, &stop, &router).await?;

        let selected = doc
            .get_exact(author, b"vault", false)
            .await?
            .context("missing entry")?;
        assert_eq!(selected.content_hash(), original.hash);

        let _blob = blobs.add_slice(&bytes).await?;
        wait_for_publication(&doc, author, edit.hash).await?;

        stop.cancel();
        assert_eq!(agent.await??, 0);
        router.shutdown().await?;
        Ok(())
    }
}

mod when_syncing_at_intervals {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_announces_a_local_edit_on_the_next_session() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(dir.path());
        publish(&writer, vec![]).await;
        let owner = identity::parse_token(writer.token.as_deref())?;
        let author = identity::topic_author(&owner.topic).id();
        let (router, doc, _blobs) = serve_topic(&owner.topic).await?;
        doc.set_bytes(author, b"vault".as_slice(), fs::read(&writer.vault_file)?)
            .await?;
        doc.start_sync(vec![]).await?;

        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let (verified, mut ready) = mpsc::unbounded_channel();
        let agent = spawn(start_agent_usecase(RawParams {
            storage: Storage::file(&writer.vault_file),
            token: writer.token.clone(),
            sync: SyncOptions {
                network: NetworkConfig {
                    peers: vec![router.endpoint().addr()],
                    ..writer.network.clone()
                },
                shutdown: stop.clone(),
                report: Arc::new(move |event| {
                    if matches!(event, AgentEvent::Verified) {
                        let _ = verified.send(());
                    }
                }),
            },
            mode: SyncMode::Interval,
            interval: Some(Duration::from_millis(100)),
            path: None,
            command: Vec::new(),
        }));
        timeout(Duration::from_secs(10), ready.recv())
            .await?
            .context("initial sync failed")?;

        let publication = publish(
            &writer,
            vec![Operation::Set("/KEY".into(), "updated".into())],
        )
        .await;

        wait_for_publication(&doc, author, publication.hash).await?;

        stop.cancel();
        assert_eq!(agent.await??, 0);
        router.shutdown().await?;
        Ok(())
    }
}

// support
// Document sync can finish before the agent has tried to download the selected blob.
async fn start_with_missing_blob(
    replica: &TestVault,
    stop: &CancellationToken,
    router: &Router,
) -> Result<JoinHandle<UsecaseResult>> {
    let (retry, mut retries) = mpsc::unbounded_channel();
    let mut params = agent_request(replica, stop.clone(), move |event| {
        if let AgentEvent::Retry(reason) = event {
            let _ = retry.send(reason);
        }
    });
    params.sync.network.peers = vec![router.endpoint().addr()];
    let agent = spawn(start_agent_usecase(params));

    let mut last_retry = None;
    timeout(Duration::from_secs(30), async {
        while let Some(reason) = retries.recv().await {
            if reason.starts_with("blob recovery:") {
                return Ok(());
            }

            last_retry = Some(reason);
        }

        Err(anyhow::anyhow!(
            "agent stopped before fetching the missing blob"
        ))
    })
    .await
    .with_context(|| {
        format!("no attempt to fetch the missing blob; last retry: {last_retry:?}")
    })??;

    Ok(agent)
}

async fn wait_for_publication(doc: &Doc, author: AuthorId, hash: Hash) -> Result<()> {
    timeout(Duration::from_secs(10), async {
        loop {
            let entry = doc.get_exact(author, b"vault", false).await?;
            if entry.is_some_and(|entry| entry.content_hash() == hash) {
                return Ok::<(), anyhow::Error>(());
            }

            sleep(Duration::from_millis(50)).await;
        }
    })
    .await??;

    Ok(())
}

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
    reader: &TestVault,
    stop: &CancellationToken,
    router: &Router,
) -> JoinHandle<UsecaseResult> {
    let mut params = agent_request(reader, stop.clone(), |_| {});
    params.sync.network.peers = vec![router.endpoint().addr()];
    spawn(start_agent_usecase(params))
}
