use super::*;

mod when_drafts_compete {
    use super::*;

    #[tokio::test]
    async fn it_accepts_only_the_first_commit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish_ops(&state, vec![Operation::Set("/KEY".into(), "before".into())]).await;

        let reader = open(&storage, member::get(state.token.as_deref())?).await?;
        let mut first = open(&storage, member::get(state.token.as_deref())?).await?;
        let mut second = open(&storage, member::get(state.token.as_deref())?).await?;
        secret::set(&mut first, "/KEY".into(), b"first".to_vec());
        secret::set(&mut second, "/KEY".into(), b"second".to_vec());

        let (a, b) = tokio::try_join!(sign(first), sign(second))?;
        let sync = SyncOptions::new(state.network.clone());
        let results = tokio::join!(publish(a, &sync, false), publish(b, &sync, false));
        let (winner, error) = match results {
            (Ok(_), Err(error)) => (b"first".as_slice(), error),
            (Err(error), Ok(_)) => (b"second".as_slice(), error),
            _ => panic!("exactly one draft should win"),
        };

        assert!(matches!(
            error.downcast::<PublishError>()?,
            PublishError::StaleDraft
        ));
        assert_eq!(secret::read(secret::get(&reader, "/KEY")?)?, b"before");
        assert_eq!(read(&state, "/KEY").await.unwrap(), winner);
        Ok(())
    }
}

mod when_the_signer_has_been_revoked {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_sealed_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish_ops(&state, vec![]).await;

        let enrolled = new_signer(&state);
        enroll(&state, &enrolled.id).await;
        let signer = || member::get(enrolled.state.token.as_deref());
        let sealed = sign(open(&storage, signer()?).await?).await?;

        let removal = remove_admin::RawParams {
            storage: storage.clone(),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            id: enrolled.id,
        };
        assert!(remove_admin::remove_admin_usecase(removal).await.is_ok());

        let file = dir.path().join("vaultemort.json");
        let revoked = fs::read(&file)?;
        let error = publish(sealed, &SyncOptions::new(state.network.clone()), false)
            .await
            .err()
            .expect("a stale draft");
        assert!(matches!(
            error.downcast::<PublishError>()?,
            PublishError::StaleDraft
        ));

        let error = sign(open(&storage, signer()?).await?)
            .await
            .err()
            .expect("unauthorized signer");
        assert_eq!(error.downcast::<Rejection>()?, Rejection::Unauthorized);
        assert_eq!(fs::read(&file)?, revoked);
        Ok(())
    }
}
