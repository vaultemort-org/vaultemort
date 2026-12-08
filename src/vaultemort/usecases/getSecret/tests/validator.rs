use super::*;

#[tokio::test]
async fn checks_the_path_and_credentials_before_opening_the_vault() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let request = |path: &str, token| RawParams {
        directory: directory.clone(),
        token,
        path: path.into(),
    };
    assert_eq!(
        rejection(parse_params(request("/app/../A", None)).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request("/app/A", None)).await),
        ParamError::InvalidToken
    );

    assert!(!directory.exists());
    let root = root(&directory);
    publish(&root, vec![Operation::Set("/app/A".into(), "value".into())]).await;
    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let other = identity::issue_for(owner.root, owner.topic, Vec::new());
    assert_eq!(
        rejection(parse_params(request("/app/A", Some(identity::token(&other)))).await),
        ParamError::UnreadableSecret
    );
    let secret = parse_params(request("/app/A", root.token.clone()))
        .await
        .unwrap();
    publish(
        &root,
        vec![Operation::Set("/app/A".into(), "replacement".into())],
    )
    .await;
    assert_eq!(secret::read(secret).unwrap(), b"value");
}
