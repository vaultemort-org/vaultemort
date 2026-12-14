use super::*;

#[tokio::test]
async fn only_a_root_enrolls_admins_who_then_read_every_secret() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![Operation::Set("/app/KEY".into(), "value".into())],
    )
    .await;
    let admin = new_signer(&root);
    let other = new_signer(&root);
    let vault = dir.path().join("vaultemort.json");
    let before = fs::read(&vault).unwrap();

    assert!(matches!(
        add_admin_usecase(enrollment(&admin.state, &admin)).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
    let malformed = RawParams {
        id: "not-a-node-id".into(),
        ..enrollment(&root, &admin)
    };
    assert!(matches!(
        add_admin_usecase(malformed).await,
        Err(UsecaseError::InvalidParams(ParamError::InvalidId))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);
    assert_eq!(read(&admin.state, "/app/KEY").await, None);

    assert!(add_admin_usecase(enrollment(&root, &admin)).await.is_ok());
    assert_eq!(read(&admin.state, "/app/KEY").await.unwrap(), b"value");
    assert!(matches!(
        add_admin_usecase(enrollment(&admin.state, &other)).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
}

// support
fn enrollment(issuer: &TestVault, signer: &Signer) -> RawParams {
    RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        id: signer.id.clone(),
    }
}
