use super::*;

#[tokio::test]
async fn checks_the_grant_inputs_without_needing_an_existing_grant() {
    let dir = tempdir().unwrap();
    let state = root(&dir.path().join("absent"));
    let recipient_id = identity::id(&identity::issue_root()).to_string();
    let request = |path: &str, id: &str| RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        path: path.into(),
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

    assert!(!state.vault_file.parent().unwrap().exists());
    publish(&state, vec![]).await;
    let params = parse_params(request("/app/", &recipient_id)).await.unwrap();
    assert_eq!(params.path, "/app/");
    assert_eq!(params.id.to_string(), recipient_id);
}
