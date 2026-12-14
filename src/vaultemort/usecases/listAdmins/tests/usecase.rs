use super::*;

#[tokio::test]
async fn lists_each_enrolled_admin_id() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(&state, vec![]).await;
    let id = identity::id(&identity::parse_token(state.token.as_deref()).unwrap()).to_string();

    let Ok(admins) = list_admins_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    else {
        panic!("expected the admin list")
    };
    assert_eq!(admins, vec![id]);
}

#[tokio::test]
async fn needs_an_accepted_vault_matching_the_token_topic() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    assert!(matches!(
        list_admins_usecase(RawParams {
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
        list_admins_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: other.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}
