use super::*;

#[tokio::test]
async fn checks_the_prefix_first_and_needs_an_admin_only_to_register() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let bad_prefix = RawParams {
        directory: directory.clone(),
        token: Some("invalid".into()),
        network: Default::default(),
        add_to: Some("/app".into()),
    };
    assert_eq!(
        rejection(parse_params(bad_prefix).await),
        ParamError::InvalidPath
    );
    assert!(!directory.exists());

    let root = root(&directory);
    let owner = identity::parse_token(root.token.as_deref()).unwrap();
    let plain_member = identity::issue_for(owner.root, owner.topic, Vec::new());
    let reader = TestVault {
        token: Some(identity::token(&plain_member)),
        ..root.clone()
    };

    let Ok(unregistered) = parse_params(RawParams {
        directory: reader.directory.clone(),
        token: reader.token.clone(),
        network: reader.network.clone(),
        add_to: None,
    })
    .await
    else {
        panic!("expected an unregistered member")
    };
    assert!(unregistered.registration.is_none());

    let registration = |issuer: &TestVault| RawParams {
        directory: issuer.directory.clone(),
        token: issuer.token.clone(),
        network: issuer.network.clone(),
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
    assert_eq!(registered.registration.unwrap().prefix, "/app/");
}
