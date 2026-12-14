use super::*;

mod when_issuing_a_member {
    use super::*;

    #[test]
    fn it_requires_a_valid_token_and_inherits_the_root_and_topic() {
        assert_eq!(get(Some("invalid")).err(), Some(Rejection::InvalidToken));

        let requester = admin::issue(None, Vec::new());
        let member = issue(&requester, Vec::new());

        assert_eq!(member.root, requester.root);
        assert_eq!(identity::vault_id(&member), identity::vault_id(&requester));
        assert_ne!(identity::id(&member), identity::id(&requester));
    }
}
