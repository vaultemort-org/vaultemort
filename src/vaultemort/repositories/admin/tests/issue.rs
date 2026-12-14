use super::*;

mod when_issuing_an_identity {
    use super::*;

    #[test]
    fn it_inherits_the_root_and_topic() {
        let first = issue(None, Vec::new());
        assert!(identity::is_root(&first));
        assert_eq!(first.root, identity::id(&first));

        let second = issue(Some(&first), Vec::new());
        assert!(!identity::is_root(&second));
        assert_eq!(second.root, first.root);
        assert_eq!(identity::vault_id(&second), identity::vault_id(&first));
        assert_ne!(identity::id(&second), identity::id(&first));
    }
}
