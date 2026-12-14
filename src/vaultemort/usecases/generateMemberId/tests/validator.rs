use super::*;

#[tokio::test]
async fn checks_the_path_and_needs_an_admin_only_to_register() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let root = root(&directory);
    let bad_path = RawParams {
        storage: Storage::file(directory.join("vaultemort.json")),
        token: root.token.clone(),
        sync: SyncOptions::default(),
        add_to: Some("/app".into()),
    };
    assert_eq!(
        rejection(parse_params(bad_path).await),
        ParamError::InvalidPath
    );
    assert!(!directory.exists());

    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let plain_member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let reader = TestVault {
        token: Some(identity::token(&plain_member)),
        ..root.clone()
    };

    let Ok(unregistered) = parse_params(RawParams {
        storage: Storage::file(&reader.vault_file),
        token: reader.token.clone(),
        sync: SyncOptions::new(reader.network.clone()),
        add_to: None,
    })
    .await
    else {
        panic!("expected an unregistered member")
    };
    assert!(unregistered.registration.is_none());

    let registration = |issuer: &TestVault| RawParams {
        storage: Storage::file(&issuer.vault_file),
        token: issuer.token.clone(),
        sync: SyncOptions::new(issuer.network.clone()),
        add_to: Some("/app/".into()),
    };

    assert!(!directory.exists());
    publish(&root, vec![]).await;
    assert_eq!(
        rejection(parse_params(registration(&reader)).await),
        ParamError::Unauthorized
    );
    let Ok(registered) = parse_params(registration(&root)).await else {
        panic!("expected a registration")
    };
    assert_eq!(registered.registration.unwrap().path, "/app/");
}
