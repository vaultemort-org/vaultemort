use super::*;

#[test]
fn a_token_is_optional_but_must_be_valid() {
    let first_root = parse_params(RawParams {
        token: None,
        network: NetworkConfig::default(),
    })
    .unwrap();
    assert!(first_root.requester.is_none());
    assert!(matches!(
        parse_params(RawParams {
            token: Some("invalid".into()),
            network: NetworkConfig::default(),
        }),
        Err(ParamError::InvalidToken)
    ));

    let member = identity::issue_root();
    let inherited = parse_params(RawParams {
        token: Some(identity::token(&member)),
        network: NetworkConfig::default(),
    })
    .unwrap();
    assert_eq!(inherited.requester.unwrap().root, member.root);
}
