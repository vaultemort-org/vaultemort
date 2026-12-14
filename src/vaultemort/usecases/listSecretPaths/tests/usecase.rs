use super::*;

#[tokio::test]
async fn lists_only_secret_paths_readable_by_the_caller() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let reader = new_signer(&state);

    publish(
        &state,
        vec![
            Operation::Set("/other/KEY".into(), "secret-other".into()),
            Operation::Set("/app/DB_URL".into(), "postgres://app".into()),
            Operation::AddMember("/app/".into(), reader.id),
        ],
    )
    .await;

    let admin_paths = list_secret_paths_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(admin_paths, vec!["/app/DB_URL", "/other/KEY"]);

    let member_paths = list_secret_paths_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&reader.state.vault_file),
        token: reader.state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(member_paths, vec!["/app/DB_URL"]);
}

#[tokio::test]
async fn needs_an_accepted_vault_matching_the_token_topic() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    assert!(matches!(
        list_secret_paths_usecase(RawParams {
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
        list_secret_paths_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&other.vault_file),
            token: other.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}
