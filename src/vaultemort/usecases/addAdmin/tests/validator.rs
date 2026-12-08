use super::*;

#[tokio::test]
async fn checks_the_input_before_reading_credentials_or_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let valid_id = identity::id(&identity::issue_root()).to_string();
    let request = |id: &str| RawParams {
        directory: directory.clone(),
        token: None,
        network: Default::default(),
        id: id.into(),
    };

    assert_eq!(
        rejection(parse_params(request("not-a-node-id")).await),
        ParamError::InvalidId
    );
    assert_eq!(
        rejection(parse_params(request(&valid_id)).await),
        ParamError::InvalidToken
    );
    assert!(!directory.exists());
}

#[tokio::test]
async fn only_a_pinned_root_can_open_a_draft_for_enrollment() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("absent"));
    let signer = new_signer(&root);
    let request = |issuer: &TestVault| RawParams {
        directory: issuer.directory.clone(),
        token: issuer.token.clone(),
        network: issuer.network.clone(),
        id: signer.id.clone(),
    };

    assert_eq!(
        rejection(parse_params(request(&signer.state)).await),
        ParamError::Unauthorized
    );
    assert!(!root.directory.exists());
    publish(&root, vec![]).await;
    let params = parse_params(request(&root)).await.unwrap();
    assert_eq!(params.id.to_string(), signer.id);
}
