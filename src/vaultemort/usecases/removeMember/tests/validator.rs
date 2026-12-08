use super::*;

#[tokio::test]
async fn checks_the_grant_inputs_without_needing_an_existing_grant() {
    let dir = tempdir().unwrap();
    let state = root(&dir.path().join("absent"));
    let recipient_id = identity::id(&identity::issue_root()).to_string();
    let request = |prefix: &str, id: &str| RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        prefix: prefix.into(),
        id: id.into(),
    };

    assert_eq!(
        rejection(parse_params(request("app", &recipient_id)).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request("/app/", "bad id")).await),
        ParamError::InvalidId
    );

    assert!(!state.directory.exists());
    publish(&state, vec![]).await;
    let params = parse_params(request("/app/", &recipient_id)).await.unwrap();
    assert_eq!(params.prefix, "/app/");
    assert_eq!(params.id.to_string(), recipient_id);
}
