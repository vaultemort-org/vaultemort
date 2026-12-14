use super::*;

#[tokio::test]
async fn requires_an_existing_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    assert!(matches!(
        list_labels_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::MissingVault))
    ));
}
