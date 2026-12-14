use super::*;

#[tokio::test]
async fn rejects_an_absent_secret_and_a_conflicting_directory_binding() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(&state, vec![]).await;
    let request = |reader: &TestVault| RawParams {
        sync: SyncOptions::default(),
        refresh: false,
        storage: Storage::file(&reader.vault_file),
        token: reader.token.clone(),
        path: "/missing".into(),
    };
    assert!(matches!(
        get_secret_usecase(request(&state)).await,
        Err(UsecaseError::InvalidParams(ParamError::UnreadableSecret))
    ));
    let other = root(dir.path());
    assert!(matches!(
        get_secret_usecase(request(&other)).await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}

#[tokio::test]
async fn refuses_a_stored_secret_outside_the_readers_grants() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(
        &state,
        vec![Operation::Set("/app/KEY".into(), "private".into())],
    )
    .await;
    let owner = identity::parse_token(state.token.as_deref()).unwrap();
    let member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let reader = TestVault {
        token: Some(identity::token(&member)),
        ..state
    };
    let request = RawParams {
        sync: SyncOptions::default(),
        refresh: false,
        storage: Storage::file(&reader.vault_file),
        token: reader.token.clone(),
        path: "/app/KEY".into(),
    };
    assert!(matches!(
        get_secret_usecase(request).await,
        Err(UsecaseError::InvalidParams(ParamError::UnreadableSecret))
    ));
}

#[tokio::test]
async fn does_not_read_the_local_vault_after_an_interrupted_sync() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(
        &state,
        vec![Operation::Set("/app/KEY".into(), "local".into())],
    )
    .await;
    let sync = SyncOptions::new(state.network);
    sync.shutdown.cancel();

    let result = get_secret_usecase(RawParams {
        storage: Storage::file(state.vault_file),
        token: state.token,
        sync,
        refresh: true,
        path: "/app/KEY".into(),
    })
    .await;

    let Err(UsecaseError::Failure(error)) = result else {
        panic!("expected an interrupted sync");
    };
    assert!(matches!(error.downcast_ref(), Some(SyncError::Cancelled)));
}
