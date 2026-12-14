use super::*;

#[tokio::test]
async fn checks_credentials_before_the_id_without_opening_the_replica() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let request = |token| RawParams {
        storage: Storage::file(directory.join("vaultemort.json")),
        token,
        sync: SyncOptions::default(),
        id: "not-a-node-id".into(),
    };

    assert_eq!(
        rejection(parse_params(request(None)).await),
        ParamError::InvalidToken
    );
    assert_eq!(
        rejection(parse_params(request(root(&directory).token)).await),
        ParamError::InvalidId
    );
    assert!(!directory.exists());
}

#[tokio::test]
async fn only_a_pinned_root_can_open_a_draft_for_enrollment() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("absent"));
    let signer = new_signer(&root);
    let request = |issuer: &TestVault| RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        id: signer.id.clone(),
    };

    assert_eq!(
        rejection(parse_params(request(&signer.state)).await),
        ParamError::Unauthorized
    );
    assert!(!root.vault_file.parent().unwrap().exists());
    publish(&root, vec![]).await;
    let params = parse_params(request(&root)).await.unwrap();
    assert_eq!(params.id.to_string(), signer.id);
}
