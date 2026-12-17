use super::*;

#[tokio::test]
async fn rejects_missing_or_malformed_tokens() {
    let dir = tempdir().unwrap();

    for token in [None, Some("bad-token".into())] {
        let error = export_vault_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(dir.path().join("vaultemort.json")),
            token,
        })
        .await
        .unwrap_err();

        assert!(matches!(
            error,
            UsecaseError::InvalidParams(ParamError::InvalidToken)
        ));
    }
}

#[tokio::test]
async fn rejects_missing_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());

    let error = export_vault_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(dir.path().join("vaultemort.json")),
        token: state.token,
    })
    .await
    .unwrap_err();

    assert!(matches!(
        error,
        UsecaseError::InvalidParams(ParamError::MissingVault)
    ));
}
