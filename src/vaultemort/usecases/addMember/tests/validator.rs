use super::*;

#[tokio::test]
async fn rejects_a_malformed_grant_before_opening_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let valid_id = identity::id(&identity::issue_root()).to_string();
    let owner = root(&directory);
    let grant = |token, path: &str, id: &str| RawParams {
        storage: Storage::file(directory.join("vaultemort.json")),
        token,
        sync: SyncOptions::default(),
        path: path.into(),
        id: id.into(),
    };

    assert_eq!(
        rejection(parse_params(grant(owner.token.clone(), "/app", &valid_id)).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(grant(owner.token, "/app/", "not-an-id")).await),
        ParamError::InvalidId
    );
    assert_eq!(
        rejection(parse_params(grant(None, "/app/", &valid_id)).await),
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
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        path: "/app/".into(),
        id: recipient_id.clone(),
    };

    publish(&root, vec![]).await;
    let outsider = new_signer(&root);
    assert_eq!(
        rejection(parse_params(grant(&outsider.state)).await),
        ParamError::Unauthorized
    );
    let params = parse_params(grant(&root)).await.unwrap();
    assert_eq!(params.path, "/app/");
    assert_eq!(params.id.to_string(), recipient_id);
}
