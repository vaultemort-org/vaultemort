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

    #[tokio::test]
    async fn it_confirms_before_the_peer_disconnects() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let owner = root(&dir.path().join("owner"));
        let peer = new_signer(&owner).state;
        let publication = publish(&owner, vec![]).await;

        let (addresses, mut listening) = mpsc::unbounded_channel();
        let publisher = sync_vault_usecase(RawParams {
            confirm: Some(publication.hash),
            token: owner.token,
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions {
                network: owner.network,
                shutdown: CancellationToken::new(),
                report: Arc::new(move |event| {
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

            sync_vault_usecase(RawParams {
                confirm: None,
                token: peer.token,
                storage: Storage::file(dir.path().join("peer").join("vaultemort.json")),
                sync: SyncOptions::new(network),
            })
            .await
        };

        tokio::try_join!(publisher, receiver)?;
        Ok(())
    }
}

mod when_storage_is_in_memory {
    use super::*;

    #[tokio::test]
    async fn it_reuses_the_verified_replica_and_publishes_back_to_disk() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let owner = root(dir.path());
        let admin = new_signer(&owner);
        publish(
            &owner,
            vec![Operation::Set("/KEY".into(), "original".into())],
        )
        .await;
        enroll(&owner, &admin.id).await;

        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let (addresses, mut listening) = mpsc::unbounded_channel();
        let seed = tokio::spawn(start_agent_usecase(start_agent::RawParams {
            token: owner.token.clone(),
            storage: Storage::file(dir.path().join("vaultemort.json")),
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
        let mut network = owner.network.clone();
        network.peers = vec![address];
        let storage = Storage::memory();
        let deadline = Duration::from_millis(150);
        let get = |storage, refresh, check_timeout| {
            let mut offline = owner.network.clone();
            offline.check_timeout = check_timeout;
            get_secret::get_secret_usecase(get_secret::RawParams {
                sync: SyncOptions::new(offline),
                refresh,
                storage,
                token: admin.state.token.clone(),
                path: "/KEY".into(),
            })
        };

        sync_vault_usecase(RawParams {
            storage: storage.clone(),
            token: admin.state.token.clone(),
            sync: SyncOptions::new(network.clone()),
            confirm: None,
        })
        .await?;

        assert_eq!(
            get(storage.clone(), false, Duration::ZERO).await?,
            b"original"
        );

        let Err(UsecaseError::Failure(fresh)) = get(Storage::memory(), false, deadline).await
        else {
            panic!("an independent replica needs a peer");
        };
        assert!(matches!(fresh.downcast_ref(), Some(SyncError::MissingPeer)));

        let Err(UsecaseError::Failure(refresh)) = get(storage.clone(), true, deadline).await else {
            panic!("an explicit refresh needs a peer");
        };
        assert!(refresh.to_string().contains("check deadline"));
        assert!(!refresh.is::<SyncError>());

        let publication = publish_vault::publish_vault_usecase(publish_vault::RawParams {
            storage: storage.clone(),
            token: admin.state.token.clone(),
            sync: SyncOptions::new(network),
            operations: vec![Operation::Set("/KEY".into(), "updated".into())],
            confirm: true,
            expected_version: None,
        })
        .await?;

        let accepted = fs::read(dir.path().join("vaultemort.json"))?;
        assert_eq!(publication.hash, iroh_blobs::Hash::new(&accepted));
        assert_eq!(get(storage, false, Duration::ZERO).await?, b"updated");

        stop.cancel();
        assert_eq!(seed.await??, 0);
        Ok(())
    }
}
