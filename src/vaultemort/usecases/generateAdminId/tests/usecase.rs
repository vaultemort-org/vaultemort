use super::*;

#[test]
fn new_signers_inherit_root_topic_and_peers_or_override_with_explicit_peers() {
    let mut state = root(std::path::Path::new(""));
    let owner = identity::parse_token(state.token.as_deref()).unwrap();
    let seed_a = iroh::SecretKey::generate().public();
    let seed_b = iroh::SecretKey::generate().public();

    let Ok(admin) = generate_admin_id_usecase(RawParams {
        token: state.token.clone(),
        peers: vec![seed_a],
    }) else {
        panic!("expected an admin identity")
    };
    assert_eq!(admin.root, owner.root);
    assert_eq!(admin.peers, vec![seed_a]);
    assert_eq!(identity::vault_id(&admin), identity::vault_id(&owner));
    assert!(!identity::is_root(&admin));
    assert_ne!(identity::id(&admin), identity::id(&owner));

    let Ok(inherited) = generate_admin_id_usecase(RawParams {
        token: Some(identity::token(&admin)),
        peers: Vec::new(),
    }) else {
        panic!("expected inherited admin identity")
    };
    assert_eq!(inherited.peers, vec![seed_a]);

    let Ok(overridden) = generate_admin_id_usecase(RawParams {
        token: Some(identity::token(&admin)),
        peers: vec![seed_b],
    }) else {
        panic!("expected overridden admin identity")
    };
    assert_eq!(overridden.peers, vec![seed_b]);

    state.token = Some("invalid".into());
    assert!(matches!(
        generate_admin_id_usecase(RawParams {
            token: state.token.clone(),
            peers: Vec::new(),
        }),
        Err(UsecaseError::InvalidParams(ParamError::InvalidToken))
    ));
}
