use super::*;

#[tokio::test]
async fn rejects_an_absent_secret_and_a_conflicting_directory_binding() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(&state, vec![]).await;
    let request = |reader: &TestVault| RawParams {
        directory: reader.directory.clone(),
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
        directory: reader.directory.clone(),
        token: reader.token.clone(),
        path: "/app/KEY".into(),
    };
    assert!(matches!(
        get_secret_usecase(request).await,
        Err(UsecaseError::InvalidParams(ParamError::UnreadableSecret))
    ));
}
