use super::*;

#[tokio::test]
async fn exports_exact_signed_encrypted_vault_json() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let observer = new_signer(&state);

    publish(
        &state,
        vec![Operation::Set(
            "/app/DB_URL".into(),
            "postgres://super-secret".into(),
        )],
    )
    .await;
    let stored = fs::read_to_string(&state.vault_file).unwrap();

    let exported = export_vault_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&observer.state.vault_file),
        token: observer.state.token.clone(),
    })
    .await
    .unwrap();

    let signed: SignedVault = serde_json::from_str(&exported).unwrap();
    assert_eq!(exported, stored);
    assert!(signed.content.secrets.contains_key("/app/DB_URL"));
    assert!(!exported.contains("postgres://super-secret"));
}
