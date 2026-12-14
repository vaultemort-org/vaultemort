use super::*;

mod when_the_caller_is_root {
    use super::*;

    #[tokio::test]
    async fn it_enrolls_and_removes_other_admins() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

        let signer = identity::parse_token(state.token.as_deref())?;
        let root_id = identity::id(&signer);
        let mut vault = vault::open(&storage, signer).await?;

        let admin = issue(Some(&vault.member), Vec::new());
        let admin_id = identity::id(&admin);

        add(&mut vault, admin_id)?;
        assert!(list(&vault).contains(&admin_id.to_string()));

        remove(&mut vault, admin_id)?;
        assert!(!list(&vault).contains(&admin_id.to_string()));

        assert_eq!(remove(&mut vault, root_id), Err(Rejection::RootEnrollment));
        Ok(())
    }
}

mod when_the_caller_is_a_delegated_admin {
    use super::*;

    #[tokio::test]
    async fn it_rejects_enrollment() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

        let owner = identity::parse_token(state.token.as_deref())?;
        let admin = issue(Some(&owner), Vec::new());
        let admin_id = identity::id(&admin);
        let mut vault = vault::open(&storage, admin).await?;

        assert_eq!(add(&mut vault, admin_id), Err(Rejection::Unauthorized));
        Ok(())
    }
}
