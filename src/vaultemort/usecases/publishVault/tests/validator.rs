use super::*;

#[tokio::test]
async fn rejects_bad_credentials_before_opening_a_publication_draft() {
    let dir = tempdir().unwrap();
    let mut state = root(&dir.path().join("absent"));
    let params = |state: &TestVault| RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations: vec![],
        expected_version: None,
    };
    let valid = params(&state);
    state.token = Some("invalid".into());
    assert_eq!(
        rejection(parse_params(params(&state)).await),
        ParamError::InvalidToken
    );
    state.token = None;
    assert_eq!(
        rejection(parse_params(params(&state)).await),
        ParamError::InvalidToken
    );
    assert!(!state.directory.exists());
    assert!(parse_params(valid).await.is_ok());
    assert!(!state.directory.join("vaultemort.json").exists());
}

#[tokio::test]
async fn checks_each_operation_in_the_batch() {
    let valid_id = identity::id(&identity::issue_root()).to_string();
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("absent"));
    let batch = |last| RawParams {
        directory: root.directory.clone(),
        token: root.token.clone(),
        network: root.network.clone(),
        operations: vec![Operation::Set("/app/KEY".into(), "first".into()), last],
        expected_version: None,
    };
    for (operation, error) in [
        (
            Operation::Set("relative".into(), "bad".into()),
            ParamError::InvalidPath,
        ),
        (
            Operation::Delete("/bad/../path".into()),
            ParamError::InvalidPath,
        ),
        (
            Operation::AddMember("/app/".into(), "not-an-id".into()),
            ParamError::InvalidId,
        ),
        (
            Operation::RemoveMember("app".into(), valid_id),
            ParamError::InvalidPath,
        ),
    ] {
        assert_eq!(rejection(parse_params(batch(operation)).await), error);
    }

    assert!(!root.directory.exists());
    assert!(
        parse_params(batch(Operation::Delete("/app/KEY".into())))
            .await
            .is_ok()
    );
}
