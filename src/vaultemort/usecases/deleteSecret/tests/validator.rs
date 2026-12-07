use super::*;

#[tokio::test]
async fn checks_the_path_and_credentials_before_opening_the_vault() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let request = |path: &str, token| RawParams {
        directory: directory.clone(),
        token,
        network: Default::default(),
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
    publish(&root, vec![]).await;
    let params = parse_params(request("/app/A", root.token)).await.unwrap();
    assert_eq!(params.path, "/app/A");
}
