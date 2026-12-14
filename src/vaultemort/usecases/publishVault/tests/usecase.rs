use super::*;

mod when_publishing_a_batch {
    use super::*;

    #[tokio::test]
    async fn it_publishes_only_the_final_values_and_recipients() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        let owner = identity::parse_token(state.token.as_deref()).unwrap();
        let member = identity::issue_for(owner.root, owner.topic, Vec::new());
        let reader = TestVault {
            token: Some(identity::token(&member)),
            ..state.clone()
        };
        publish(
            &state,
            vec![
                Operation::Set("/app/A".into(), "first".into()),
                Operation::Delete("/app/A".into()),
                Operation::Set("/app/A".into(), "final".into()),
                Operation::Set("/application/B".into(), "other".into()),
                Operation::AddMember("/app/".into(), identity::id(&member).to_string()),
            ],
        )
        .await;
        assert_eq!(read(&reader, "/app/A").await.unwrap(), b"final");
        assert_eq!(read(&reader, "/application/B").await, None);
        publish(
            &state,
            vec![Operation::RemoveMember(
                "/app/".into(),
                identity::id(&member).to_string(),
            )],
        )
        .await;
        assert_eq!(read(&reader, "/app/A").await, None);
        assert_eq!(read(&state, "/app/A").await.unwrap(), b"final");
        let bytes = fs::read_to_string(dir.path().join("vaultemort.json")).unwrap();
        assert!(!bytes.contains("final"));
        assert!(!bytes.contains("AGE-SECRET-KEY"));
    }
}

mod when_a_batch_fails {
    use super::*;

    #[tokio::test]
    async fn it_preserves_the_accepted_vault() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        publish(&state, vec![]).await;
        let path = dir.path().join("vaultemort.json");
        let before = fs::read(&path).unwrap();
        let result = publish_vault_usecase(RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![
                Operation::Set("/app/OK".into(), "secret".into()),
                Operation::Delete("/bad/../path".into()),
            ],
            confirm: false,
            expected_version: None,
        })
        .await;
        assert!(matches!(result, Err(UsecaseError::InvalidParams(_))));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

mod when_staging_is_interrupted {
    use super::*;

    #[tokio::test]
    async fn it_preserves_the_accepted_vault_after_restart() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        publish(
            &state,
            vec![Operation::Set("/KEY".into(), "accepted".into())],
        )
        .await;
        let path = dir.path().join("vaultemort.json");
        let before = fs::read(&path).unwrap();
        fs::write(dir.path().join("unfinished"), b"truncated").unwrap();
        assert_eq!(read(&state.clone(), "/KEY").await.unwrap(), b"accepted");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        assert_eq!(
            fs::metadata(dir.path().join("vaultemort.json.lock"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        fs::write(&path, b"{}").unwrap();
        assert!(matches!(
            get_secret::get_secret_usecase(get_secret::RawParams {
                sync: SyncOptions::default(),
                refresh: false,
                storage: Storage::file(&state.vault_file),
                token: state.token.clone(),
                path: "/KEY".into()
            })
            .await,
            Err(UsecaseError::Failure(_))
        ));
    }
}

mod when_a_batch_is_malformed {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_batch_before_opening_the_file() {
        let dir = tempdir().unwrap();
        let root = root(dir.path());
        let outsider = new_signer(&root).state;
        let malformed = |issuer: &TestVault| RawParams {
            storage: Storage::file(&issuer.vault_file),
            token: issuer.token.clone(),
            sync: SyncOptions::new(issuer.network.clone()),
            operations: vec![Operation::Delete("relative".into())],
            confirm: false,
            expected_version: None,
        };

        assert!(matches!(
            publish_vault_usecase(malformed(&outsider)).await,
            Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
        ));
        assert!(!dir.path().join("vaultemort.json.lock").exists());
        publish(&root, vec![]).await;
        let vault = dir.path().join("vaultemort.json");
        let before = fs::read(&vault).unwrap();
        assert!(matches!(
            publish_vault_usecase(malformed(&outsider)).await,
            Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
        ));
        assert!(matches!(
            publish_vault_usecase(malformed(&root)).await,
            Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
        ));
        assert_eq!(fs::read(vault).unwrap(), before);
    }
}

mod when_the_expected_version_is_stale {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_publication() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        let first = publish(&state, vec![Operation::Set("/app/A".into(), "1".into())]).await;

        let stale_version = VaultVersion {
            admins_version: first.admins_version,
            version: 0,
        };
        let stale = publish_vault_usecase(RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![Operation::Set("/app/A".into(), "2".into())],
            confirm: false,
            expected_version: Some(stale_version),
        })
        .await;

        let Err(UsecaseError::Failure(error)) = stale else {
            panic!("expected stale draft failure");
        };
        assert!(matches!(
            error.downcast_ref::<crate::PublishError>(),
            Some(crate::PublishError::StaleDraft)
        ));

        let current = publish_vault_usecase(RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![Operation::Set("/app/A".into(), "2".into())],
            confirm: false,
            expected_version: Some(first.vault_version()),
        })
        .await;
        assert!(current.is_ok());
    }
}

mod when_initializing_a_vault {
    use super::*;

    #[tokio::test]
    async fn it_checks_the_expected_version() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());

        let wrong_initial = publish_vault_usecase(RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![],
            confirm: false,
            expected_version: Some(VaultVersion {
                admins_version: 0,
                version: 1,
            }),
        })
        .await;
        let Err(UsecaseError::Failure(error)) = wrong_initial else {
            panic!("expected stale draft failure");
        };
        assert!(matches!(
            error.downcast_ref::<crate::PublishError>(),
            Some(crate::PublishError::StaleDraft)
        ));

        let zero_initial = publish_vault_usecase(RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![],
            confirm: false,
            expected_version: Some(VaultVersion {
                admins_version: 0,
                version: 0,
            }),
        })
        .await;
        assert!(zero_initial.is_ok());
    }
}

mod when_waiting_for_confirmation {
    use super::*;

    #[tokio::test]
    async fn it_serves_the_same_endpoint_past_the_announcement_window() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let owner = root(&dir.path().join("owner"));
        let peer = new_signer(&owner);

        let (addresses, mut listening) = mpsc::unbounded_channel();
        let publisher = publish_vault_usecase(RawParams {
            confirm: true,
            token: owner.token,
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions {
                report: Arc::new(move |event| {
                    eprintln!("publisher: {event:?}");
                    if let AgentEvent::Listening { address, .. } = event {
                        addresses.send(address).unwrap();
                    }
                }),
                ..SyncOptions::new(owner.network)
            },
            expected_version: None,
            operations: vec![
                Operation::Set("/app/KEY".into(), "new".into()),
                Operation::AddMember("/app/".into(), peer.id),
            ],
        });

        let peer_dir = dir.path().join("peer");
        let receiver = async {
            let address = listening.recv().await.expect("publisher started");
            sleep(Duration::from_millis(1500)).await;

            let mut network = peer.state.network;
            network.peers = vec![address];

            sync_vault_usecase(sync_vault::RawParams {
                confirm: None,
                token: peer.state.token,
                storage: Storage::file(peer_dir.join("vaultemort.json")),
                sync: SyncOptions::new(network),
            })
            .await
        };

        let (publication, ()) = tokio::try_join!(publisher, receiver)?;
        let received = fs::read(peer_dir.join("vaultemort.json"))?;

        assert_eq!(iroh_blobs::Hash::new(&received), publication.hash);
        assert!(listening.try_recv().is_err());

        Ok(())
    }
}

mod when_an_agent_owns_the_replica {
    use super::*;

    #[tokio::test]
    async fn it_rejects_confirmed_publish_before_saving() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let owner = root(dir.path());
        publish(&owner, vec![]).await;
        let file = dir.path().join("vaultemort.json");
        let before = fs::read(&file)?;
        let storage = Storage::file(&owner.vault_file);
        let _agent = storage::with_lock(&storage, |replica| {
            storage::try_lease(replica, storage::LeaseKind::Agent)
        })
        .await?
        .unwrap();

        let result = publish_vault_usecase(RawParams {
            confirm: true,
            token: owner.token,
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions::new(owner.network),
            expected_version: None,
            operations: vec![Operation::Set("/app/KEY".into(), "new".into())],
        })
        .await;

        assert!(matches!(
            result,
            Err(UsecaseError::InvalidParams(ParamError::AgentRunning))
        ));
        assert_eq!(fs::read(file)?, before);

        Ok(())
    }
}
