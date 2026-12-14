use super::*;

#[tokio::test]
async fn removing_an_admin_revokes_signing_and_reading_but_never_a_pinned_root() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![Operation::Set("/app/KEY".into(), "value".into())],
    )
    .await;
    let admin = new_signer(&root);
    enroll(&root, &admin.id).await;
    assert_eq!(read(&admin.state, "/app/KEY").await.unwrap(), b"value");

    let root_id = identity::id(&identity::parse_token(root.token.as_deref()).unwrap()).to_string();
    assert!(matches!(
        remove_admin_usecase(RawParams {
            storage: Storage::file(&root.vault_file),
            token: root.token.clone(),
            sync: SyncOptions::new(root.network.clone()),
            id: root_id,
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::RootEnrollment))
    ));
    let own_removal = RawParams {
        storage: Storage::file(&admin.state.vault_file),
        token: admin.state.token.clone(),
        sync: SyncOptions::new(admin.state.network.clone()),
        id: admin.id.clone(),
    };
    assert!(matches!(
        remove_admin_usecase(own_removal).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));

    let removal = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        id: admin.id.clone(),
    };
    assert!(remove_admin_usecase(removal).await.is_ok());
    assert_eq!(read(&admin.state, "/app/KEY").await, None);
    assert_eq!(read(&root, "/app/KEY").await.unwrap(), b"value");

    let bytes = fs::read(dir.path().join("vaultemort.json")).unwrap();
    let vault: SignedVault = from_slice(&bytes).unwrap();
    let revoked = identity::parse_token(admin.state.token.as_deref()).unwrap();
    let ciphertext = &vault.content.secrets["/app/KEY"];
    assert!(encryption::decrypt(ciphertext, &revoked.secret_key).is_err());

    let attempt = publish_vault::RawParams {
        storage: Storage::file(&admin.state.vault_file),
        token: admin.state.token.clone(),
        sync: SyncOptions::new(admin.state.network.clone()),
        operations: vec![],
        confirm: false,
        expected_version: None,
    };
    assert!(matches!(
        publish_vault_usecase(attempt).await,
        Err(UsecaseError::InvalidParams(
            publish_vault::ParamError::Unauthorized
        ))
    ));
}
