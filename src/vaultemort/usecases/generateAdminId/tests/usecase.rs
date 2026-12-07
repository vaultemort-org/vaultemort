use super::*;

#[test]
fn new_signers_inherit_the_pinned_root_and_topic_without_becoming_root() {
    let mut state = root(std::path::Path::new(""));
    let owner = identity::parse_token(state.token.as_deref()).unwrap();
    let Ok(admin) = generate_admin_id_usecase(RawParams {
        token: state.token.clone(),
    }) else {
        panic!("expected an admin identity")
    };
    assert_eq!(admin.root, owner.root);
    assert_eq!(identity::vault_id(&admin), identity::vault_id(&owner));
    assert!(!identity::is_root(&admin));
    assert_ne!(identity::id(&admin), identity::id(&owner));

    state.token = Some("invalid".into());
    assert!(matches!(
        generate_admin_id_usecase(RawParams {
            token: state.token.clone(),
        }),
        Err(UsecaseError::InvalidParams(ParamError::InvalidToken))
    ));
}
