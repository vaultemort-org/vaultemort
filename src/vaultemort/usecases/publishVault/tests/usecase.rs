use super::*;

#[tokio::test]
async fn publishes_only_the_final_values_and_effective_recipients() {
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

#[tokio::test]
async fn failed_batch_preserves_the_entire_previous_snapshot() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(&state, vec![]).await;
    let path = dir.path().join("vaultemort.json");
    let before = fs::read(&path).unwrap();
    let result = publish_vault_usecase(RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![
            Operation::Set("/app/OK".into(), "secret".into()),
            Operation::Delete("/bad/../path".into()),
        ],
        confirm: false,
        report: |_| {},
        expected_version: None,
    })
    .await;
    assert!(matches!(result, Err(UsecaseError::InvalidParams(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn interrupted_staging_does_not_replace_the_accepted_vault_after_restart() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(
        &state,
        vec![Operation::Set("/KEY".into(), "accepted".into())],
    )
    .await;
    let path = dir.path().join("vaultemort.json");
    let before = fs::read(&path).unwrap();
    let private = dir.path().join(".vaultemort");
    fs::write(private.join("unfinished"), b"truncated").unwrap();
    assert_eq!(read(&state.clone(), "/KEY").await.unwrap(), b"accepted");
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(
        fs::metadata(private.join("vault-id"))
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
    assert!(!private.join("endpoint-key").exists());
    fs::write(&path, b"{}").unwrap();
    assert!(matches!(
        get_secret::get_secret_usecase(get_secret::RawParams {
            directory: state.directory.clone(),
            token: state.token.clone(),
            network: state.network.clone(),
            sync: false,
            shutdown: CancellationToken::new(),
            report: |_| {},
            path: "/KEY".into()
        })
        .await,
        Err(UsecaseError::Failure(_))
    ));
}

#[tokio::test]
async fn rejects_a_bad_batch_before_opening_the_directory_or_checking_authority() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    let outsider = new_signer(&root).state;
    let malformed = |issuer: &TestVault| RawParams {
        directory: issuer.directory.clone(),
        token: issuer.token.clone(),
        network: issuer.network.clone(),
        operations: vec![Operation::Delete("relative".into())],
        confirm: false,
        report: |_| {},
        expected_version: None,
    };

    assert!(matches!(
        publish_vault_usecase(malformed(&outsider)).await,
        Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
    ));
    assert!(!dir.path().join(".vaultemort").exists());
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

#[tokio::test]
async fn rejects_publish_when_expected_version_is_stale() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let first = publish(&state, vec![Operation::Set("/app/A".into(), "1".into())]).await;

    let stale_version = VaultVersion {
        admins_version: first.admins_version,
        version: 0,
    };
    let stale = publish_vault_usecase(RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![Operation::Set("/app/A".into(), "2".into())],
        confirm: false,
        report: |_| {},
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
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![Operation::Set("/app/A".into(), "2".into())],
        confirm: false,
        report: |_| {},
        expected_version: Some(first.vault_version()),
    })
    .await;
    assert!(current.is_ok());
}

#[tokio::test]
async fn checks_expected_version_on_an_uninitialized_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());

    let wrong_initial = publish_vault_usecase(RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![],
        confirm: false,
        report: |_| {},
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
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![],
        confirm: false,
        report: |_| {},
        expected_version: Some(VaultVersion {
            admins_version: 0,
            version: 0,
        }),
    })
    .await;
    assert!(zero_initial.is_ok());
}

#[tokio::test]
async fn confirmed_publish_serves_the_same_endpoint_past_the_announcement_window()
-> anyhow::Result<()> {
    let dir = tempdir()?;
    let owner = root(&dir.path().join("owner"));
    let peer = new_signer(&owner);

    let (addresses, mut listening) = mpsc::unbounded_channel();
    let publisher = publish_vault_usecase(RawParams {
        confirm: true,
        token: owner.token,
        directory: owner.directory,
        network: owner.network,
        expected_version: None,
        operations: vec![
            Operation::Set("/app/KEY".into(), "new".into()),
            Operation::AddMember("/app/".into(), peer.id),
        ],
        report: move |event| {
            eprintln!("publisher: {event:?}");
            if let AgentEvent::Listening { address, .. } = event {
                addresses.send(address).unwrap();
            }
        },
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
            directory: peer_dir.clone(),
            network,
            shutdown: CancellationToken::new(),
            report: |event| eprintln!("receiver: {event:?}"),
        })
        .await
    };

    let (publication, ()) = tokio::try_join!(publisher, receiver)?;
    let received = fs::read(peer_dir.join("vaultemort.json"))?;

    assert_eq!(iroh_blobs::Hash::new(&received), publication.hash);
    assert!(listening.try_recv().is_err());

    Ok(())
}

#[tokio::test]
async fn a_busy_agent_rejects_confirmed_publish_before_saving() -> anyhow::Result<()> {
    use crate::utils::storage;

    let dir = tempdir()?;
    let owner = root(dir.path());
    publish(&owner, vec![]).await;
    let file = dir.path().join("vaultemort.json");
    let before = fs::read(&file)?;
    let _agent = storage::try_lease(&storage::lock(dir.path())?, "agent.lock")?.unwrap();

    let result = publish_vault_usecase(RawParams {
        confirm: true,
        report: |_| {},
        token: owner.token,
        directory: owner.directory,
        network: owner.network,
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
