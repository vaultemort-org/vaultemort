use super::*;

#[tokio::test]
async fn checks_the_application_path_and_token_without_touching_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let member = root(&directory);
    let request = |token, path: &str, command: &[&str]| RawParams {
        storage: Storage::file(directory.join("vaultemort.json")),
        token,
        sync: SyncOptions::default(),
        path: path.into(),
        command: command.iter().map(OsString::from).collect(),
    };

    assert_eq!(
        rejection(parse_params(request(member.token.clone(), "/app/", &[])).await),
        ParamError::InvalidCommand
    );
    assert_eq!(
        rejection(parse_params(request(member.token.clone(), "/app/", &[""])).await),
        ParamError::InvalidCommand
    );
    assert_eq!(
        rejection(parse_params(request(member.token.clone(), "app", &["true"])).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request(None, "/app/", &["true"])).await),
        ParamError::InvalidToken
    );

    let mut memory = request(member.token.clone(), "/app/", &["true"]);
    memory.storage = Storage::memory();
    memory.sync.network.check_timeout = Duration::ZERO;
    assert_eq!(
        rejection(parse_params(memory).await),
        ParamError::InvalidDuration
    );

    let params = parse_params(request(member.token, "/app/", &["true"]))
        .await
        .unwrap();
    assert_eq!(params.app.path, "/app/");
    assert_eq!(params.app.command, [OsString::from("true")]);
    assert!(!directory.exists());
}

#[tokio::test]
async fn checks_the_bound_vault_topic_before_waiting_for_a_snapshot() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("replica"));
    let other = super::root(&dir.path().join("replica"));
    let request = |token| RawParams {
        storage: Storage::file(&root.vault_file),
        token,
        sync: SyncOptions::default(),
        path: "/".into(),
        command: vec!["true".into()],
    };

    assert!(parse_params(request(other.token.clone())).await.is_ok());
    assert!(!root.vault_file.parent().unwrap().exists());

    publish(&root, vec![]).await;
    assert_eq!(
        rejection(parse_params(request(other.token)).await),
        ParamError::WrongVault
    );
    assert!(parse_params(request(root.token)).await.is_ok());
}
