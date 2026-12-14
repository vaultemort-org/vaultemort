use super::*;

#[tokio::test]
async fn rejects_missing_or_malformed_tokens() {
    let dir = tempdir().unwrap();

    for token in [None, Some("bad-token".into())] {
        let error = list_secret_paths_usecase(RawParams {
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
