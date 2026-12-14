use super::*;

mod when_checking_the_pinned_root {
    use super::*;

    #[test]
    fn it_prevents_removing_the_root() {
        let first = issue(None, Vec::new());
        assert_eq!(require_root(&first), Ok(()));
        assert_eq!(
            require_removable(&first, identity::id(&first)),
            Err(Rejection::RootEnrollment)
        );

        let second = issue(Some(&first), Vec::new());
        assert_eq!(require_root(&second), Err(Rejection::Unauthorized));
        assert_eq!(require_removable(&second, identity::id(&second)), Ok(()));
    }
}
