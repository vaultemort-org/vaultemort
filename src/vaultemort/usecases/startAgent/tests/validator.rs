use super::*;

#[tokio::test]
async fn checks_the_command_and_interval_before_binding_a_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let mut params = raw_params(&state);
    params.path = Some("/app/".into());
    assert_eq!(
        rejection(parse_params(params).await),
        ParamError::InvalidCommand
    );
    assert_eq!(
        rejection(
            parse_params(RawParams {
                sync: SyncMode::Interval,
                interval: Some(Duration::ZERO),
                ..raw_params(&state)
            })
            .await
        ),
        ParamError::InvalidDuration
    );
    assert!(!dir.path().join(".vaultemort").exists());
}

#[tokio::test]
async fn accepts_the_same_request_repeatedly_without_touching_the_directory() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let state = root(&directory);
    let request = || RawParams {
        sync: SyncMode::Interval,
        interval: None,
        path: Some("/app/".into()),
        command: vec!["true".into()],
        ..raw_params(&state)
    };

    let first = parse_params(request()).await.unwrap();
    let second = parse_params(request()).await.unwrap();

    assert_eq!(first.application.unwrap().path, "/app/");
    assert_eq!(second.application.unwrap().path, "/app/");
    assert!(!directory.exists());
}

// support
fn raw_params(vault: &TestVault) -> RawParams<fn(AgentEvent)> {
    RawParams {
        directory: vault.directory.clone(),
        token: vault.token.clone(),
        network: vault.network.clone(),
        shutdown: CancellationToken::new(),
        report: |_| {},
        sync: SyncMode::Live,
        interval: None,
        path: None,
        command: Vec::new(),
    }
}
