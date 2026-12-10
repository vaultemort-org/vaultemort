use super::*;

#[tokio::test]
async fn rejects_missing_or_malformed_tokens() {
    let dir = tempdir().unwrap();

    for token in [None, Some("bad-token".into())] {
        let error = list_secret_paths_usecase(RawParams {
            directory: dir.path().to_owned(),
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
