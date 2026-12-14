use super::*;

#[tokio::test]
async fn checks_the_path_before_the_credentials() {
    let dir = tempdir().unwrap();
    let request = |path: &str| RawParams {
        directory: dir.path().to_owned(),
        token: None,
        network: NetworkConfig::default(),
        sync: false,
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| {},
        path: path.into(),
    };

    assert_eq!(
        rejection(parse_params(request("/app/../A")).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request("/app/A")).await),
        ParamError::InvalidToken
    );
}

#[tokio::test]
async fn accepts_the_same_request_repeatedly_without_touching_the_directory() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let state = root(&directory);
    let request = || RawParams {
        directory: directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        sync: true,
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| {},
        path: "/app/A".into(),
    };

    assert!(parse_params(request()).await.is_ok());
    assert!(parse_params(request()).await.is_ok());

    assert!(!directory.exists());
}

#[tokio::test]
async fn rejects_a_directory_bound_to_another_vault() {
    let dir = tempdir().unwrap();
    let owner = root(dir.path());
    publish(&owner, vec![]).await;
    let other = root(dir.path());

    let result = parse_params(RawParams {
        directory: other.directory.clone(),
        token: other.token.clone(),
        network: other.network.clone(),
        sync: false,
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| {},
        path: "/app/KEY".into(),
    })
    .await;

    assert_eq!(rejection(result), ParamError::WrongVault);
}

#[tokio::test]
async fn rejects_a_zero_check_timeout_only_when_syncing() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let request = |sync| RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: NetworkConfig {
            check_timeout: Duration::ZERO,
            ..state.network.clone()
        },
        sync,
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| {},
        path: "/app/KEY".into(),
    };

    assert_eq!(
        rejection(parse_params(request(true)).await),
        ParamError::InvalidDuration
    );
    assert!(parse_params(request(false)).await.is_ok());
}
