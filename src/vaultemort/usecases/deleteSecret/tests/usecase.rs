use super::*;

#[tokio::test]
async fn deletes_one_secret_and_leaves_the_vault_untouched_for_an_ambiguous_path() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![
            Operation::Set("/app/A".into(), "first".into()),
            Operation::Set("/app/B".into(), "second".into()),
        ],
    )
    .await;
    let vault = dir.path().join("vaultemort.json");
    let before = fs::read(&vault).unwrap();

    let ambiguous = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        path: "/app/../A".into(),
    };
    assert!(matches!(
        delete_secret_usecase(ambiguous).await,
        Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);

    let outsider = new_signer(&root).state;
    let attempt = RawParams {
        storage: Storage::file(&outsider.vault_file),
        token: outsider.token.clone(),
        sync: SyncOptions::new(outsider.network.clone()),
        path: "/app/A".into(),
    };
    assert!(matches!(
        delete_secret_usecase(attempt).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);

    let deletion = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        path: "/app/A".into(),
    };
    assert!(delete_secret_usecase(deletion).await.is_ok());
    assert_eq!(read(&root, "/app/A").await, None);
    assert_eq!(read(&root, "/app/B").await.unwrap(), b"second");

    let before: SignedVault = from_slice(&before).unwrap();
    let after: SignedVault = from_slice(&fs::read(vault).unwrap()).unwrap();
    assert_eq!(
        before.content.secrets["/app/B"],
        after.content.secrets["/app/B"]
    );
}
