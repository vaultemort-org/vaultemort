use super::*;

#[tokio::test]
async fn grants_one_path_without_exposing_other_paths() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![
            Operation::Set("/app/KEY".into(), "inside".into()),
            Operation::Set("/other/KEY".into(), "outside".into()),
        ],
    )
    .await;
    let vault = dir.path().join("vaultemort.json");
    let before: SignedVault = from_slice(&fs::read(&vault).unwrap()).unwrap();
    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let reader = TestVault {
        token: Some(identity::token(&member)),
        ..root.clone()
    };
    let grant = |issuer: &TestVault, path: &str| RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        path: path.into(),
        id: identity::id(&member).to_string(),
    };

    assert!(matches!(
        add_member_usecase(grant(&reader, "/app/")).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
    assert!(matches!(
        add_member_usecase(grant(&root, "/app")).await,
        Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
    ));
    assert_eq!(read(&reader, "/app/KEY").await, None);

    assert!(add_member_usecase(grant(&root, "/app/")).await.is_ok());
    assert_eq!(read(&reader, "/app/KEY").await.unwrap(), b"inside");
    assert_eq!(read(&reader, "/other/KEY").await, None);

    let after: SignedVault = from_slice(&fs::read(&vault).unwrap()).unwrap();
    assert_eq!(
        before.content.secrets["/other/KEY"],
        after.content.secrets["/other/KEY"]
    );

    let admin = new_signer(&root);
    enroll(&root, &admin.id).await;
    assert!(
        add_member_usecase(grant(&admin.state, "/other/"))
            .await
            .is_ok()
    );
    assert_eq!(read(&reader, "/other/KEY").await.unwrap(), b"outside");
}

#[tokio::test]
async fn only_publish_creates_a_vault() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let grant = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        path: "/app/".into(),
        id: identity::id(&member).to_string(),
    };

    assert!(matches!(
        add_member_usecase(grant).await,
        Err(UsecaseError::InvalidParams(ParamError::MissingVault))
    ));
    assert!(!dir.path().join("vaultemort.json").exists());
}
