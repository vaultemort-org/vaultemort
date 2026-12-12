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
        confirm: false,
        report: |_| {},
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
        confirm: false,
        report: |_| {},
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

#[tokio::test]
async fn rejects_a_zero_timeout_before_opening_the_vault() {
    let dir = tempdir().unwrap();
    let mut owner = root(&dir.path().join("owner"));
    owner.network.check_timeout = Duration::ZERO;
    let raw_params = RawParams {
        confirm: true,
        report: |_| {},
        token: owner.token,
        directory: owner.directory.clone(),
        network: owner.network,
        operations: vec![],
        expected_version: None,
    };

    let result = parse_params(raw_params).await;

    assert_eq!(rejection(result), ParamError::InvalidDuration);
    assert!(!owner.directory.exists());
}
