use super::*;

#[tokio::test]
async fn checks_the_command_and_interval_before_binding_a_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let mut params = raw_params(&state);
    params.prefix = Some("/app/".into());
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
async fn returns_the_open_agent_and_holds_its_lease_until_the_context_is_dropped() {
    let dir = tempdir().unwrap();
    let state = root(&dir.path().join("absent"));
    let request = RawParams {
        sync: SyncMode::Interval,
        interval: None,
        prefix: Some("/app/".into()),
        command: vec!["true".into()],
        ..raw_params(&state)
    };

    let params = parse_params(request).await.unwrap();
    assert_eq!(
        rejection(parse_params(raw_params(&state)).await),
        ParamError::AgentRunning
    );
    assert_eq!(params.application.as_ref().unwrap().prefix, "/app/");
    drop(params);
    assert!(parse_params(raw_params(&state)).await.is_ok());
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
        prefix: None,
        command: Vec::new(),
    }
}
