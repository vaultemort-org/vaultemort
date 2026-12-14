use super::*;

mod when_no_peers_are_available {
    use super::*;

    #[tokio::test]
    async fn it_preserves_the_committed_bytes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        let member = identity::parse_token(state.token.as_deref())?;
        publish(&state, vec![]).await;
        publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;
        let committed = fs::read(&state.vault_file)?;

        broadcast(&storage, &state.network, &member).await?;

        assert_eq!(fs::read(&state.vault_file)?, committed);
        Ok(())
    }
}
