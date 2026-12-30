use super::*;

#[tokio::test]
async fn validates_the_token_before_opening_the_snapshot_for_listing() {
    let dir = tempdir().unwrap();
    let root = root(&dir.path().join("absent"));
    let request = |token| RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&root.vault_file),
        token,
    };
    assert_eq!(
        rejection(parse_params(request(Some("invalid".into()))).await),
        ParamError::InvalidToken
    );
    assert!(!root.vault_file.parent().unwrap().exists());

    let root_id = identity::id(&identity::parse_token(root.token.as_deref()).unwrap()).to_string();
    publish(&root, vec![]).await;
    let params = parse_params(request(root.token.clone())).await.unwrap();
    let members = member::list(&params.vault);
    assert!(members.iter().any(|(_, id)| *id == root_id));
}
