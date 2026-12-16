use super::*;

mod when_restarting_with_a_missing_blob {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_recovers_without_a_new_entry() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(&dir.path().join("writer"));
        let publication = publish(&writer, vec![]).await;
        let owner = identity::parse_token(writer.token.as_deref())?;
        let bytes = fs::read(&writer.vault_file)?;
        let reader = TestVault {
            vault_file: dir.path().join("reader").join("vaultemort.json"),
            ..writer
        };

        let peer = TestPeer::start(&owner.topic).await?;
        peer.advertise(
            publication.admins_version,
            publication.version,
            Hash::new(&bytes),
        );

        let first_stop = CancellationToken::new();
        let _cancel_first = first_stop.clone().drop_guard();
        let first = start_with_missing_blob(&reader, &first_stop, peer.addr()).await?;
        let active = reader.vault_file.clone();
        assert!(!active.exists());
        first_stop.cancel();
        assert_eq!(first.await??, 0);

        peer.add_blob(&bytes).await?;
        let second_stop = CancellationToken::new();
        let _cancel_second = second_stop.clone().drop_guard();
        let second = start_replica(&reader, &second_stop, peer.addr());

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
        peer.shutdown().await?;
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
        assert!(matches!(
            accept_publication(
                &Storage::file(&offline.vault_file),
                &member,
                &initial,
                |_| {}
            )
            .await?,
            crate::repositories::vault::Acceptance::Accepted(_)
        ));
        publish(
            &offline,
            vec![Operation::Set("/KEY".into(), "stale".into())],
        )
        .await;
        publish(&owner, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
        let extra_admin = new_signer(&owner).id;
        enroll(&owner, &extra_admin).await;
        let newer = fs::read(file)?;
        let newer_signed: crate::SignedVault = serde_json::from_slice(&newer)?;
        let peer = TestPeer::start(&member.topic).await?;
        let selected = peer
            .publish_bytes(
                newer_signed.content.admins_version,
                newer_signed.content.version,
                newer.clone(),
            )
            .await?;
        let stop = CancellationToken::new();
        let agent = start_replica(&offline, &stop, peer.addr());
        timeout(Duration::from_secs(15), async {
            while fs::read(&offline.vault_file).ok().as_ref() != Some(&newer) {
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await?;
        stop.cancel();
        assert!(matches!(agent.await?, Ok(0)));
        assert_eq!(peer.selected_hash(), Some(selected));
        peer.shutdown().await?;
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
        let mut peer = TestPeer::start(&owner.topic).await?;
        writer.network.peers = vec![peer.addr()];

        let receive = spawn(async move {
            let sender = loop {
                let event = peer
                    .next_event()
                    .await
                    .context("peer event stream closed")?;
                if let MeshEvent::Updated { from: Some(sender) } = event {
                    break sender;
                }
            };

            let hash = peer.selected_hash().context("missing selected hash")?;
            let bytes = peer.download_from(hash, sender).await?;
            peer.shutdown().await?;
            Ok::<(Hash, Vec<u8>), anyhow::Error>((hash, bytes))
        });

        publish(&writer, vec![]).await;
        let local = fs::read(dir.path().join("vaultemort.json"))?;
        let hash = Hash::new(&local);

        let (received_hash, bytes) = timeout(Duration::from_secs(5), receive)
            .await
            .context("peer did not receive the committed entry and blob")???;
        assert_eq!(
            received_hash, hash,
            "first offer must be the committed revision"
        );
        assert_eq!(bytes, local);
        Ok(())
    }
}

mod when_a_peer_is_missing_its_selected_blob {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_publishes_the_newer_local_edit_without_waiting_for_an_older_blob() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(dir.path());
        let owner = identity::parse_token(writer.token.as_deref())?;
        let original = publish(&writer, vec![]).await;
        let edit = publish(
            &writer,
            vec![Operation::Set("/KEY".into(), "updated".into())],
        )
        .await;
        let peer = TestPeer::start(&owner.topic).await?;
        peer.advertise(original.admins_version, original.version, original.hash);

        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let agent = start_replica(&writer, &stop, peer.addr());

        wait_for_publication(&peer, edit.hash).await?;

        stop.cancel();
        assert_eq!(agent.await??, 0);
        peer.shutdown().await?;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_recovers_a_newer_peer_vault_after_its_blob_arrives() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(dir.path());
        let owner = identity::parse_token(writer.token.as_deref())?;
        publish(&writer, vec![Operation::Set("/KEY".into(), "older".into())]).await;
        let older_bytes = fs::read(&writer.vault_file)?;

        let newer_publication =
            publish(&writer, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
        let newer_bytes = fs::read(&writer.vault_file)?;

        let reader = TestVault {
            vault_file: dir.path().join("reader").join("vaultemort.json"),
            ..writer.clone()
        };
        assert!(matches!(
            accept_publication(
                &Storage::file(&reader.vault_file),
                &owner,
                &older_bytes,
                |_| {},
            )
            .await?,
            crate::repositories::vault::Acceptance::Accepted(_)
        ));

        let peer = TestPeer::start(&owner.topic).await?;
        peer.advertise(
            newer_publication.admins_version,
            newer_publication.version,
            newer_publication.hash,
        );

        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let agent = start_with_missing_blob(&reader, &stop, peer.addr()).await?;

        assert_eq!(fs::read(&reader.vault_file)?, older_bytes);

        peer.add_blob(&newer_bytes).await?;
        timeout(Duration::from_secs(15), async {
            while fs::read(&reader.vault_file).ok().as_ref() != Some(&newer_bytes) {
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .context("reader did not adopt newer vault after blob arrived")?;

        stop.cancel();
        assert_eq!(agent.await??, 0);
        peer.shutdown().await?;
        Ok(())
    }
}

mod when_root_reconnects_with_an_older_vault {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_keeps_the_admins_newer_changes() -> Result<()> {
        let dir = tempdir()?;
        let owner = root(&dir.path().join("root"));
        publish(
            &owner,
            vec![Operation::Set("/KEY".into(), "initial".into())],
        )
        .await;
        let admin = new_signer(&owner);
        enroll(&owner, &admin.id).await;

        let initial_bytes = fs::read(&owner.vault_file)?;
        let admin_vault = TestVault {
            vault_file: dir.path().join("admin").join("vaultemort.json"),
            ..admin.state.clone()
        };
        let admin_member = identity::parse_token(admin_vault.token.as_deref())?;
        assert!(matches!(
            accept_publication(
                &Storage::file(&admin_vault.vault_file),
                &admin_member,
                &initial_bytes,
                |_| {},
            )
            .await?,
            crate::repositories::vault::Acceptance::Accepted(_)
        ));

        publish(
            &admin_vault,
            vec![Operation::Set("/KEY".into(), "from-admin".into())],
        )
        .await;
        let admin_bytes = fs::read(&admin_vault.vault_file)?;

        let admin_stop = CancellationToken::new();
        let _cancel_admin = admin_stop.clone().drop_guard();
        let (admin_addr_tx, mut admin_addrs) = mpsc::unbounded_channel();
        let (admin_retry_tx, mut admin_retries) = mpsc::unbounded_channel();
        let admin_params =
            agent_request(&admin_vault, admin_stop.clone(), move |event| match event {
                AgentEvent::Listening { address, .. } => {
                    let _ = admin_addr_tx.send(address);
                }
                AgentEvent::Retry(reason) => {
                    let _ = admin_retry_tx.send(reason);
                }
                _ => (),
            });
        let admin_agent = spawn(start_agent_usecase(admin_params));
        let admin_addr = timeout(Duration::from_secs(10), admin_addrs.recv())
            .await?
            .context("admin agent did not start")?;

        let root_stop = CancellationToken::new();
        let _cancel_root = root_stop.clone().drop_guard();
        let root_agent = start_replica(&owner, &root_stop, admin_addr);

        timeout(Duration::from_secs(15), async {
            while fs::read(&owner.vault_file).ok().as_ref() != Some(&admin_bytes) {
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .context("root did not converge to the admin's newer vault")?;

        assert_eq!(fs::read(&admin_vault.vault_file)?, admin_bytes);
        assert_eq!(fs::read(&owner.vault_file)?, admin_bytes);
        while let Ok(reason) = admin_retries.try_recv() {
            assert!(
                !reason.contains("older or conflicts"),
                "stale root selection should not overwrite admin selection: {reason}"
            );
        }

        root_stop.cancel();
        admin_stop.cancel();
        assert_eq!(root_agent.await??, 0);
        assert_eq!(admin_agent.await??, 0);
        Ok(())
    }
}

mod when_syncing_at_intervals {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_announces_a_local_edit_on_the_next_session() -> Result<()> {
        let dir = tempdir()?;
        let writer = root(dir.path());
        let initial = publish(&writer, vec![]).await;
        let owner = identity::parse_token(writer.token.as_deref())?;
        let peer = TestPeer::start(&owner.topic).await?;
        peer.publish_bytes(
            initial.admins_version,
            initial.version,
            fs::read(&writer.vault_file)?,
        )
        .await?;

        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let (verified, mut ready) = mpsc::unbounded_channel();
        let agent = spawn(start_agent_usecase(RawParams {
            storage: Storage::file(&writer.vault_file),
            token: writer.token.clone(),
            sync: SyncOptions {
                network: NetworkConfig {
                    peers: vec![peer.addr()],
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

        wait_for_publication(&peer, publication.hash).await?;

        stop.cancel();
        assert_eq!(agent.await??, 0);
        peer.shutdown().await?;
        Ok(())
    }
}

// support
// Peer sync can finish before the agent has tried to download the selected blob.
async fn start_with_missing_blob(
    replica: &TestVault,
    stop: &CancellationToken,
    peer_addr: EndpointAddr,
) -> Result<JoinHandle<UsecaseResult>> {
    let (retry, mut retries) = mpsc::unbounded_channel();
    let mut params = agent_request(replica, stop.clone(), move |event| {
        if let AgentEvent::Retry(reason) = event {
            let _ = retry.send(reason);
        }
    });
    params.sync.network.peers = vec![peer_addr];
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

async fn wait_for_publication(peer: &TestPeer, hash: Hash) -> Result<()> {
    timeout(Duration::from_secs(10), async {
        loop {
            if peer.selected_hash() == Some(hash) {
                return Ok::<(), anyhow::Error>(());
            }

            sleep(Duration::from_millis(50)).await;
        }
    })
    .await??;

    Ok(())
}

fn start_replica(
    reader: &TestVault,
    stop: &CancellationToken,
    peer_addr: EndpointAddr,
) -> JoinHandle<UsecaseResult> {
    let mut params = agent_request(reader, stop.clone(), |_| {});
    params.sync.network.peers = vec![peer_addr];
    spawn(start_agent_usecase(params))
}
