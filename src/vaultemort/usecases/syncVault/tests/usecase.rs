use super::*;

mod when_peer_sync_starts {
    use super::*;

    #[tokio::test]
    async fn it_syncs_once_and_exits() {
        let seed_dir = tempdir().unwrap();
        let client_dir = tempdir().unwrap();

        let owner = root(seed_dir.path());
        let worker = new_signer(&owner);
        publish(
            &owner,
            vec![
                Operation::Set("/app/KEY".into(), "from-seed".into()),
                Operation::AddMember("/app/".into(), worker.id.clone()),
            ],
        )
        .await;

        let seed_stop = CancellationToken::new();
        let (addr_tx, mut addr_rx) = mpsc::unbounded_channel();
        let seed_params = start_agent::RawParams {
            token: owner.token.clone(),
            storage: Storage::file(seed_dir.path().join("vaultemort.json")),
            sync: SyncOptions {
                network: owner.network.clone(),
                shutdown: seed_stop.clone(),
                report: Arc::new(move |event| {
                    if let AgentEvent::Listening { address: addr, .. } = event {
                        let _ = addr_tx.send(addr);
                    }
                }),
            },
            mode: SyncMode::Live,
            interval: None,
            path: None,
            command: Vec::new(),
        };
        let seed_task = tokio::spawn(start_agent_usecase(seed_params));
        let seed_addr = timeout(Duration::from_secs(5), addr_rx.recv())
            .await
            .unwrap()
            .unwrap();

        let seed_id = seed_addr.id;
        let mut client_network = owner.network.clone();
        client_network.peers = vec![seed_addr];
        let (reported, mut reports) = mpsc::unbounded_channel();
        let outcome = sync_vault_usecase(RawParams {
            confirm: None,
            token: worker.state.token.clone(),
            storage: Storage::file(client_dir.path().join("vaultemort.json")),
            sync: SyncOptions {
                network: client_network,
                shutdown: CancellationToken::new(),
                report: Arc::new(move |event| {
                    let _ = reported.send(event);
                }),
            },
        })
        .await;
        assert!(outcome.is_ok(), "{outcome:?}");

        let owner_member = identity::parse_token(owner.token.as_deref()).unwrap();
        let mut listening_vault_ids = Vec::new();
        let mut synced_peers = Vec::new();
        while let Ok(event) = reports.try_recv() {
            match event {
                AgentEvent::Listening { vault_id, .. } => listening_vault_ids.push(vault_id),
                AgentEvent::Synced(peer) => synced_peers.push(peer),
                AgentEvent::Verified | AgentEvent::Retry(_) => (),
            }
        }
        assert_eq!(listening_vault_ids, vec![identity::vault_id(&owner_member)]);
        assert!(synced_peers.contains(&seed_id));

        let client_state = TestVault {
            vault_file: client_dir.path().join("vaultemort.json"),
            ..worker.state.clone()
        };
        assert_eq!(
            read(&client_state, "/app/KEY").await,
            Some(b"from-seed".to_vec())
        );

        seed_stop.cancel();
        assert!(matches!(seed_task.await.unwrap(), Ok(0)));
    }
}

mod when_a_peer_connects_once {
    use super::*;
    use anyhow::Context;

    #[tokio::test]
    async fn it_confirms_before_the_peer_disconnects() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let owner = root(&dir.path().join("owner"));
        let peer = new_signer(&owner).state;
        let publication = publish(&owner, vec![]).await;
        let replica = dir.path().join("peer").join("vaultemort.json");

        let (addresses, mut listening) = mpsc::unbounded_channel();
        let publisher = sync_vault_usecase(RawParams {
            confirm: Some(publication.hash),
            token: owner.token,
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions {
                network: owner.network,
                shutdown: CancellationToken::new(),
                report: Arc::new(move |event| {
                    eprintln!("publisher: {event:?}");
                    if let AgentEvent::Listening { address, .. } = event {
                        let _ = addresses.send(address);
                    }
                }),
            },
        });

        let receiver = async {
            let publisher_address = listening.recv().await.expect("publisher started");
            let mut network = peer.network;
            network.peers = vec![publisher_address];
            let mut sync = SyncOptions::new(network);
            sync.report = Arc::new(|event| eprintln!("receiver: {event:?}"));

            sync_vault_usecase(RawParams {
                confirm: None,
                token: peer.token,
                storage: Storage::file(&replica),
                sync,
            })
            .await
            .context("receiver failed to sync")
        };

        let publisher = async { publisher.await.context("publisher failed to confirm") };
        tokio::try_join!(publisher, receiver)?;
        assert_eq!(iroh_blobs::Hash::new(fs::read(replica)?), publication.hash);
        Ok(())
    }
}

mod when_storage_is_in_memory {
    use super::*;

    mod when_synced_from_a_peer {
        use super::*;

        #[tokio::test]
        async fn it_reads_without_contacting_the_peer_again() -> anyhow::Result<()> {
            let dir = tempdir()?;
            let seed = start_seed(dir.path()).await?;
            let storage = sync_memory(&seed).await?;

            let value = get(&seed.admin, storage, false, Duration::ZERO).await?;

            assert_eq!(value, b"original");
            Ok(())
        }
    }

    mod when_a_new_handle_has_no_peer {
        use super::*;

        #[tokio::test]
        async fn it_reports_a_missing_peer() {
            let dir = tempdir().unwrap();
            let owner = root(dir.path());

            let result = get(&owner, Storage::memory(), false, OFFLINE_DEADLINE).await;

            let Err(UsecaseError::Failure(error)) = result else {
                panic!("an independent replica needs a peer");
            };
            assert!(matches!(error.downcast_ref(), Some(SyncError::MissingPeer)));
        }
    }

    mod when_a_refresh_has_no_peer {
        use super::*;

        #[tokio::test]
        async fn it_fails_at_the_check_deadline() -> anyhow::Result<()> {
            let dir = tempdir()?;
            let seed = start_seed(dir.path()).await?;
            let storage = sync_memory(&seed).await?;

            let result = get(&seed.admin, storage, true, OFFLINE_DEADLINE).await;

            let Err(UsecaseError::Failure(error)) = result else {
                panic!("an explicit refresh needs a peer");
            };
            assert!(error.to_string().contains("check deadline"));
            assert!(!error.is::<SyncError>());
            Ok(())
        }
    }

    mod when_publishing_a_change {
        use super::*;

        #[tokio::test]
        async fn it_writes_the_change_back_to_the_peer_file() -> anyhow::Result<()> {
            let dir = tempdir()?;
            let seed = start_seed(dir.path()).await?;
            let storage = sync_memory(&seed).await?;

            let publication = publish_vault::publish_vault_usecase(publish_vault::RawParams {
                storage: storage.clone(),
                token: seed.admin.token.clone(),
                sync: SyncOptions::new(seed.network.clone()),
                operations: vec![Operation::Set("/KEY".into(), "updated".into())],
                confirm: true,
                expected_version: None,
            })
            .await?;

            let accepted = fs::read(dir.path().join("vaultemort.json"))?;
            assert_eq!(publication.hash, iroh_blobs::Hash::new(&accepted));
            assert_eq!(
                get(&seed.admin, storage, false, Duration::ZERO).await?,
                b"updated"
            );
            Ok(())
        }
    }
}

// support
const OFFLINE_DEADLINE: Duration = Duration::from_millis(150);

struct Seed {
    admin: TestVault,
    network: NetworkConfig,
    _stop: DropGuard,
}

async fn start_seed(dir: &Path) -> anyhow::Result<Seed> {
    let owner = root(dir);
    let admin = new_signer(&owner);
    publish(
        &owner,
        vec![Operation::Set("/KEY".into(), "original".into())],
    )
    .await;
    enroll(&owner, &admin.id).await;

    let stop = CancellationToken::new();
    let (addresses, mut listening) = mpsc::unbounded_channel();
    tokio::spawn(start_agent_usecase(start_agent::RawParams {
        token: owner.token.clone(),
        storage: Storage::file(&owner.vault_file),
        sync: SyncOptions {
            network: owner.network.clone(),
            shutdown: stop.clone(),
            report: Arc::new(move |event| {
                if let AgentEvent::Listening { address, .. } = event {
                    let _ = addresses.send(address);
                }
            }),
        },
        mode: SyncMode::Live,
        interval: None,
        path: None,
        command: Vec::new(),
    }));
    let address = timeout(Duration::from_secs(5), listening.recv())
        .await?
        .unwrap();

    let mut network = owner.network;
    network.peers = vec![address];

    Ok(Seed {
        admin: admin.state,
        network,
        _stop: stop.drop_guard(),
    })
}

async fn sync_memory(seed: &Seed) -> anyhow::Result<Storage> {
    let storage = Storage::memory();

    sync_vault_usecase(RawParams {
        storage: storage.clone(),
        token: seed.admin.token.clone(),
        sync: SyncOptions::new(seed.network.clone()),
        confirm: None,
    })
    .await?;

    Ok(storage)
}

// The reader's own network has no peers, so only the replica can answer.
async fn get(
    reader: &TestVault,
    storage: Storage,
    refresh: bool,
    check_timeout: Duration,
) -> get_secret::UsecaseResult {
    let mut offline = reader.network.clone();
    offline.check_timeout = check_timeout;

    get_secret::get_secret_usecase(get_secret::RawParams {
        sync: SyncOptions::new(offline),
        refresh,
        storage,
        token: reader.token.clone(),
        path: "/KEY".into(),
    })
    .await
}
