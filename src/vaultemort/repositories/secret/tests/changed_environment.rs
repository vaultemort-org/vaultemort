use super::*;

mod when_loading_an_application {
    use super::*;

    #[tokio::test]
    async fn it_limits_secrets_to_the_path_and_skips_unchanged_revisions() -> Result<()> {
        let dir = tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish(
            &state,
            vec![
                Operation::Set("/app/KEY".into(), "app".into()),
                Operation::Set("/other/KEY".into(), "other".into()),
            ],
        )
        .await;

        let member = identity::parse_token(state.token.as_deref())?;
        let change = changed_environment(&storage, &member, "/app/", None).await?;
        let Some((revision, environment)) = change else {
            panic!("expected the published environment")
        };
        assert_eq!(
            environment,
            Environment::from([("KEY".into(), "app".into())])
        );

        let unchanged = changed_environment(&storage, &member, "/app/", Some(revision)).await?;
        assert!(unchanged.is_none());
        Ok(())
    }
}
