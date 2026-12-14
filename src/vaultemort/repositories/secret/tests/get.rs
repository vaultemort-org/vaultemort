use super::*;

mod when_editing_a_secret {
    use super::*;

    #[tokio::test]
    async fn it_reads_staged_values_until_deletion() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(
            &state,
            vec![Operation::Set("/KEY".into(), "committed".into())],
        )
        .await;

        let signer = member::get(state.token.as_deref())?;
        let mut vault = vault::open(&storage, signer).await?;
        assert_eq!(read(get(&vault, "/KEY")?)?, b"committed");

        set(&mut vault, "/KEY".into(), b"staged".to_vec());
        assert_eq!(read(get(&vault, "/KEY")?)?, b"staged");

        delete(&mut vault, "/KEY");
        let error = get(&vault, "/KEY")
            .err()
            .expect("a deleted secret is unreadable");
        assert_eq!(error.downcast::<Rejection>()?, Rejection::UnreadableSecret);
        Ok(())
    }
}

mod when_the_member_has_no_grant {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_read() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

        let owner = identity::parse_token(state.token.as_deref())?;
        let outsider = identity::issue_for(owner.root, owner.topic, Vec::new());
        let vault = vault::open(&storage, outsider).await?;

        let error = get(&vault, "/KEY")
            .err()
            .expect("an ungranted secret is unreadable");
        assert_eq!(error.downcast::<Rejection>()?, Rejection::UnreadableSecret);
        Ok(())
    }
}
