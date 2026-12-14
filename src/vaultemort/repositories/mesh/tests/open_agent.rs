use super::*;

mod when_a_broadcast_is_in_progress {
    use super::*;

    #[tokio::test]
    async fn it_waits_for_the_broadcast_to_finish() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let owner = root(dir.path());
        let storage = Storage::file(&owner.vault_file);
        let member = identity::parse_token(owner.token.as_deref())?;
        let broadcast = storage::with_lock(&storage, |replica| {
            storage::try_lease(replica, LeaseKind::Broadcast)
        })
        .await?
        .unwrap();

        let agent = open_agent(&storage, &member, Schedule::Live, owner.network);
        tokio::pin!(agent);
        let blocked = time::timeout(Duration::from_millis(100), &mut agent).await;
        drop(broadcast);
        let opened = time::timeout(Duration::from_secs(2), agent).await?;

        assert!(blocked.is_err());
        assert!(opened.is_ok());
        Ok(())
    }
}

mod when_an_agent_is_running {
    use super::*;

    #[tokio::test]
    async fn it_rejects_a_second_agent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let owner = root(dir.path());
        let storage = Storage::file(&owner.vault_file);
        let member = identity::parse_token(owner.token.as_deref())?;
        let _running = open_agent(&storage, &member, Schedule::Live, owner.network.clone()).await?;

        let second = open_agent(&storage, &member, Schedule::Live, owner.network).await;

        assert_eq!(
            crate::test_support::rejection(second),
            Rejection::AgentRunning
        );
        Ok(())
    }
}
