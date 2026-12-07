use super::*;

#[tokio::test]
async fn checks_the_command_prefix_and_token_without_touching_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let request = |token, prefix: &str, command: &[&str]| RawParams {
        directory: directory.clone(),
        token,
        shutdown: CancellationToken::new(),
        prefix: prefix.into(),
        command: command.iter().map(OsString::from).collect(),
    };

    assert_eq!(
        rejection(parse_params(request(None, "/app/", &[])).await),
        ParamError::InvalidCommand
    );
    assert_eq!(
        rejection(parse_params(request(None, "/app/", &[""])).await),
        ParamError::InvalidCommand
    );
    assert_eq!(
        rejection(parse_params(request(None, "app", &["true"])).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request(None, "/app/", &["true"])).await),
        ParamError::InvalidToken
    );
    let member = root(&directory);
    let params = parse_params(request(member.token, "/app/", &["true"]))
        .await
        .unwrap();
    assert_eq!(params.app.prefix, "/app/");
    assert_eq!(params.app.command, [OsString::from("true")]);
    assert!(!directory.exists());
}

#[tokio::test]
async fn checks_the_bound_vault_topic_before_waiting_for_a_snapshot() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("replica"));
    let other = super::root(&dir.path().join("replica"));
    let request = |token| RawParams {
        directory: root.directory.clone(),
        token,
        shutdown: CancellationToken::new(),
        prefix: "/".into(),
        command: vec!["true".into()],
    };

    assert!(parse_params(request(other.token.clone())).await.is_ok());
    assert!(!root.directory.exists());

    publish(&root, vec![]).await;
    fs::remove_file(root.directory.join("vaultemort.json")).unwrap();
    assert_eq!(
        rejection(parse_params(request(other.token)).await),
        ParamError::WrongVault
    );
    assert!(parse_params(request(root.token)).await.is_ok());
}
