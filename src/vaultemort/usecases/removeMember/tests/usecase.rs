use super::*;

#[tokio::test]
async fn revoking_a_path_reencrypts_its_secrets_for_the_remaining_readers() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let reader = TestVault {
        token: Some(identity::token(&member)),
        ..root.clone()
    };
    publish(
        &root,
        vec![
            Operation::Set("/app/KEY".into(), "value".into()),
            Operation::AddMember("/app/".into(), identity::id(&member).to_string()),
        ],
    )
    .await;
    assert_eq!(read(&reader, "/app/KEY").await.unwrap(), b"value");

    let vault = dir.path().join("vaultemort.json");
    let before = fs::read(&vault).unwrap();
    let revocation = |issuer: &TestVault| RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        path: "/app/".into(),
        id: identity::id(&member).to_string(),
    };
    let outsider = new_signer(&root).state;
    assert!(matches!(
        remove_member_usecase(revocation(&outsider)).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);

    assert!(remove_member_usecase(revocation(&root)).await.is_ok());
    assert_eq!(read(&reader, "/app/KEY").await, None);
    assert_eq!(read(&root, "/app/KEY").await.unwrap(), b"value");

    let bytes = fs::read(&vault).unwrap();
    let revoked: SignedVault = from_slice(&bytes).unwrap();
    let ciphertext = &revoked.content.secrets["/app/KEY"];
    assert!(encryption::decrypt(ciphertext, &member.secret_key).is_err());
    assert!(!revoked.content.access.contains_key("/app/"));

    assert!(remove_member_usecase(revocation(&root)).await.is_ok());
    let unchanged: SignedVault = from_slice(&fs::read(vault).unwrap()).unwrap();
    assert_eq!(unchanged.content.secrets, revoked.content.secrets);
    assert_eq!(unchanged.content.access, revoked.content.access);
}
