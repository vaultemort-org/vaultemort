use super::*;

#[tokio::test]
async fn reports_metadata_and_admin_role_without_decrypting_secrets() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let observer = new_signer(&state);

    let published = publish(
        &state,
        vec![Operation::Set(
            "/app/DB_URL".into(),
            "postgres://app".into(),
        )],
    )
    .await;

    let admin_status = vault_status_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(admin_status.vault_id, published.vault_id);
    assert_eq!(admin_status.version, published.vault_version());
    assert_eq!(
        admin_status.version.admins_version,
        published.admins_version
    );
    assert_eq!(admin_status.secret_count, 1);
    assert_eq!(admin_status.admin_count, 1);
    assert!(admin_status.is_admin);

    let observer_status = vault_status_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&observer.state.vault_file),
        token: observer.state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(observer_status.version, published.vault_version());
    assert_eq!(
        observer_status.version.admins_version,
        published.admins_version
    );
    assert_eq!(observer_status.secret_count, 1);
    assert_eq!(observer_status.admin_count, 1);
    assert!(!observer_status.is_admin);
}
