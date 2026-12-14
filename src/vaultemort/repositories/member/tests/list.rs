use super::*;

mod when_listing_grants {
    use super::*;

    #[tokio::test]
    async fn it_includes_admins_and_omits_empty_paths() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

        let signer = get(state.token.as_deref())?;
        let mut vault = vault::open(&storage, signer).await?;
        let root_id = identity::id(&vault.member).to_string();
        let reader = identity::id(&issue(&vault.member, Vec::new()));

        add(&mut vault, "/app/".into(), reader);
        assert_eq!(
            list(&vault),
            vec![
                ("/".into(), root_id.clone()),
                ("/app/".into(), reader.to_string())
            ]
        );

        remove(&mut vault, "/app/", reader);
        assert_eq!(list(&vault), vec![("/".into(), root_id)]);
        assert!(!vault.content.access.contains_key("/app/"));
        Ok(())
    }
}
