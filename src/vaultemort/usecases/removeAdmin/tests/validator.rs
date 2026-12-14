use super::*;

#[tokio::test]
async fn rejects_malformed_ids_and_root_removals_before_opening_the_vault() {
    let dir = tempdir().unwrap();
    let state = root(&dir.path().join("absent"));
    let malformed = RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        id: "nope".into(),
    };
    assert_eq!(
        rejection(parse_params(malformed).await),
        ParamError::InvalidId
    );

    let root_id = identity::id(&identity::parse_token(state.token.as_deref()).unwrap());
    let removal = RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        id: root_id.to_string(),
    };
    assert_eq!(
        rejection(parse_params(removal).await),
        ParamError::RootEnrollment
    );
    assert!(!state.vault_file.parent().unwrap().exists());
}
