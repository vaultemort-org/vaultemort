use super::*;

#[tokio::test]
async fn lists_explicit_and_automatic_read_all_grants_once() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let id = identity::id(&identity::parse_token(state.token.as_deref()).unwrap()).to_string();
    publish(&state, vec![Operation::AddMember("/".into(), id.clone())]).await;

    let Ok(grants) = list_members_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    else {
        panic!("expected member grants")
    };
    assert_eq!(grants, vec![("/".into(), id)]);
}

#[tokio::test]
async fn needs_an_accepted_vault_matching_the_token_topic() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    assert!(matches!(
        list_members_usecase(RawParams {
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
        list_members_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: other.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}
