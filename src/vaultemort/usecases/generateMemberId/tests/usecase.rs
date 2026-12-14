use super::*;

#[tokio::test]
async fn returns_the_registered_identity_only_after_its_grant_is_committed() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![
            Operation::Set("/app/KEY".into(), "existing".into()),
            Operation::Set("/other/KEY".into(), "outside".into()),
        ],
    )
    .await;
    let vault = root.vault_file.clone();
    let original: SignedVault = from_slice(&fs::read(&vault).unwrap()).unwrap();
    let request = |issuer: &TestVault| RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        add_to: Some("/app/".into()),
    };
    let Ok(member) = generate_member_id_usecase(request(&root)).await else {
        panic!("expected a registered member")
    };
    let registered: SignedVault = from_slice(&fs::read(&vault).unwrap()).unwrap();
    assert_eq!(
        registered.content.secrets["/other/KEY"],
        original.content.secrets["/other/KEY"]
    );
    let reader = TestVault {
        token: Some(identity::token(&member)),
        ..root
    };
    let value = get_secret::get_secret_usecase(get_secret::RawParams {
        sync: SyncOptions::default(),
        refresh: false,
        storage: Storage::file(&reader.vault_file),
        token: reader.token.clone(),
        path: "/app/KEY".into(),
    })
    .await;
    assert!(matches!(value, Ok(value) if value == b"existing"));
    let before = fs::read(dir.path().join("vaultemort.json")).unwrap();
    assert!(matches!(
        generate_member_id_usecase(request(&reader)).await,
        Err(UsecaseError::InvalidParams(_))
    ));
    assert_eq!(
        fs::read(dir.path().join("vaultemort.json")).unwrap(),
        before
    );
}

#[tokio::test]
async fn a_failed_registration_only_returns_the_member_if_its_grant_was_committed() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(&root, vec![]).await;
    let occupied = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let request = || RawParams {
        token: root.token.clone(),
        storage: Storage::file(&root.vault_file),
        sync: SyncOptions::new(NetworkConfig {
            bind: vec![occupied.local_addr().unwrap()],
            ..root.network.clone()
        }),
        add_to: Some("/app/".into()),
    };

    let Err(UsecaseError::Failure(error)) = generate_member_id_usecase(request()).await else {
        panic!("expected a committed grant with a broadcast failure");
    };
    let registration = error.downcast::<RegistrationFailure>().unwrap();
    assert!(matches!(
        registration.error.downcast_ref::<PublishError>(),
        Some(PublishError::Broadcast { .. })
    ));
    let bytes = fs::read(dir.path().join("vaultemort.json")).unwrap();
    let vault: SignedVault = from_slice(&bytes).unwrap();
    assert!(vault.content.access["/app/"].contains(&identity::id(&registration.member)));

    fs::write(dir.path().join("vaultemort.json"), b"corrupt").unwrap();
    let Err(UsecaseError::Failure(error)) = generate_member_id_usecase(request()).await else {
        panic!("expected to fail before committing another grant");
    };
    assert!(!error.is::<RegistrationFailure>());
}
