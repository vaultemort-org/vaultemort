use super::*;

#[tokio::test]
async fn rejects_invalid_token_zero_timeout_and_wrong_vault() {
    let dir = tempdir().unwrap();

    let bad_token = RawParams {
        confirm: None,
        token: None,
        directory: dir.path().to_owned(),
        network: NetworkConfig::default(),
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| (),
    };
    assert_eq!(
        rejection(parse_params(bad_token).await),
        ParamError::InvalidToken
    );

    let owner = root(dir.path());
    let zero_timeout = RawParams {
        confirm: None,
        token: owner.token.clone(),
        directory: dir.path().to_owned(),
        network: NetworkConfig {
            check_timeout: Duration::ZERO,
            ..owner.network.clone()
        },
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| (),
    };
    assert_eq!(
        rejection(parse_params(zero_timeout).await),
        ParamError::InvalidDuration
    );

    publish(&owner, vec![Operation::Set("/app/KEY".into(), "v1".into())]).await;
    let other_dir = tempdir().unwrap();
    let foreign = root(other_dir.path());
    let wrong_vault = RawParams {
        confirm: None,
        token: foreign.token.clone(),
        directory: dir.path().to_owned(),
        network: foreign.network.clone(),
        shutdown: CancellationToken::new(),
        report: |_: AgentEvent| (),
    };
    assert_eq!(
        rejection(parse_params(wrong_vault).await),
        ParamError::WrongVault
    );
}
