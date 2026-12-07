use super::*;

#[tokio::test]
async fn rejects_a_malformed_grant_before_opening_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let valid_id = identity::id(&identity::issue_root()).to_string();
    let grant = |prefix: &str, id: &str| RawParams {
        directory: directory.clone(),
        token: None,
        network: Default::default(),
        prefix: prefix.into(),
        id: id.into(),
    };

    assert_eq!(
        rejection(parse_params(grant("/app", &valid_id)).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(grant("/app/", "not-an-id")).await),
        ParamError::InvalidId
    );
    assert_eq!(
        rejection(parse_params(grant("/app/", &valid_id)).await),
        ParamError::InvalidToken
    );
    assert!(!directory.exists());
}

#[tokio::test]
async fn a_grant_requires_an_admin_of_the_open_vault() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("absent"));
    let recipient_id = identity::id(&identity::issue_root()).to_string();
    let grant = |issuer: &TestVault| RawParams {
        directory: issuer.directory.clone(),
        token: issuer.token.clone(),
        network: issuer.network.clone(),
        prefix: "/app/".into(),
        id: recipient_id.clone(),
    };

    publish(&root, vec![]).await;
    let outsider = new_signer(&root);
    assert_eq!(
        rejection(parse_params(grant(&outsider.state)).await),
        ParamError::Unauthorized
    );
    let params = parse_params(grant(&root)).await.unwrap();
    assert_eq!(params.prefix, "/app/");
    assert_eq!(params.id.to_string(), recipient_id);
}
