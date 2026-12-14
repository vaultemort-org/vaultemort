use super::*;

#[tokio::test]
async fn lists_only_secrets_readable_by_the_caller() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let reader = new_signer(&state);

    let published = publish(
        &state,
        vec![
            Operation::Set("/app/DB_URL".into(), "postgres://app".into()),
            Operation::Set("/other/KEY".into(), "secret-other".into()),
            Operation::AddMember("/app/".into(), reader.id),
        ],
    )
    .await;

    let admin_view = list_secrets_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(admin_view.version, published.vault_version());
    assert_eq!(admin_view.vault_id, published.vault_id);
    assert_eq!(admin_view.secrets.len(), 2);
    assert_eq!(admin_view.secrets["/app/DB_URL"], b"postgres://app");
    assert_eq!(admin_view.secrets["/other/KEY"], b"secret-other");

    let debug_output = format!("{admin_view:?}");
    assert!(!debug_output.contains("postgres://app"));
    assert!(!debug_output.contains("secret-other"));

    let member_view = list_secrets_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&reader.state.vault_file),
        token: reader.state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(member_view.secrets.len(), 1);
    assert_eq!(member_view.secrets["/app/DB_URL"], b"postgres://app");
}

#[tokio::test]
async fn needs_an_accepted_vault_matching_the_token_topic() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    assert!(matches!(
        list_secrets_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::MissingVault))
    ));

    publish(&state, vec![]).await;
    let other = root(dir.path());
    assert!(matches!(
        list_secrets_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&other.vault_file),
            token: other.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}
