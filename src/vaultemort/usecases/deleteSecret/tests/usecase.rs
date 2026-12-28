use super::*;

mod when_a_populated_memory_replica_has_no_confirmation_time {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_delete_without_changing_the_shared_replica() -> Result<()> {
        let dir = tempdir()?;
        let owner = root(dir.path());
        let published = publish(&owner, vec![Operation::Set("/KEY".into(), "value".into())]).await;
        let storage = Storage::memory();
        let empty = storage::read(&storage).await?;
        storage::write(&storage, &empty, fs::read(&owner.vault_file)?).await?;
        let mut sync = SyncOptions::new(owner.network);
        sync.network.check_timeout = Duration::ZERO;

        let result = delete_secret_usecase(RawParams {
            storage: storage.clone(),
            token: owner.token,
            sync,
            path: "/KEY".into(),
        })
        .await;

        assert!(matches!(
            result,
            Err(UsecaseError::InvalidParams(ParamError::InvalidDuration))
        ));
        assert_eq!(storage::revision(&storage).await?, Some(published.hash));
        Ok(())
    }
}

mod when_the_secret_has_metadata {
    use super::*;

    #[tokio::test]
    async fn it_removes_only_that_secrets_entries() {
        let dir = tempdir().unwrap();
        let owner = root(dir.path());
        publish(
            &owner,
            vec![
                Operation::Set("/app/A".into(), "first".into()),
                Operation::Set("/app/A_2".into(), "second".into()),
                Operation::SetMetadata("secret:/app/A:note".into(), "remove me".into()),
                Operation::SetMetadata("secret:/app/A_2:note".into(), "keep me".into()),
            ],
        )
        .await;

        delete_secret_usecase(RawParams {
            storage: Storage::file(&owner.vault_file),
            token: owner.token.clone(),
            sync: SyncOptions::new(owner.network.clone()),
            path: "/app/A".into(),
        })
        .await
        .unwrap();

        let entries = list_metadata::list_metadata_usecase(list_metadata::RawParams {
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions::default(),
            token: owner.token.clone(),
            prefix: None,
        })
        .await
        .unwrap();
        assert_eq!(
            entries,
            BTreeMap::from([("secret:/app/A_2:note".into(), "keep me".into())])
        );
    }
}

mod when_the_vault_has_no_metadata {
    use super::*;

    #[tokio::test]
    async fn it_leaves_the_metadata_field_absent() {
        let dir = tempdir().unwrap();
        let owner = root(dir.path());
        publish(
            &owner,
            vec![Operation::Set("/app/A".into(), "first".into())],
        )
        .await;

        delete_secret_usecase(RawParams {
            storage: Storage::file(&owner.vault_file),
            token: owner.token.clone(),
            sync: SyncOptions::new(owner.network.clone()),
            path: "/app/A".into(),
        })
        .await
        .unwrap();

        let after: SignedVault = from_slice(&fs::read(&owner.vault_file).unwrap()).unwrap();
        assert!(after.content.metadata.is_none());
    }
}

#[tokio::test]
async fn deletes_one_secret_and_leaves_the_vault_untouched_for_an_ambiguous_path() {
    let dir = tempdir().unwrap();
    let root = root(dir.path());
    publish(
        &root,
        vec![
            Operation::Set("/app/A".into(), "first".into()),
            Operation::Set("/app/B".into(), "second".into()),
        ],
    )
    .await;
    let vault = dir.path().join("vaultemort.json");
    let before = fs::read(&vault).unwrap();

    let ambiguous = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        path: "/app/../A".into(),
    };
    assert!(matches!(
        delete_secret_usecase(ambiguous).await,
        Err(UsecaseError::InvalidParams(ParamError::InvalidPath))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);

    let outsider = new_signer(&root).state;
    let attempt = RawParams {
        storage: Storage::file(&outsider.vault_file),
        token: outsider.token.clone(),
        sync: SyncOptions::new(outsider.network.clone()),
        path: "/app/A".into(),
    };
    assert!(matches!(
        delete_secret_usecase(attempt).await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));
    assert_eq!(fs::read(&vault).unwrap(), before);

    let deletion = RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
        path: "/app/A".into(),
    };
    assert!(delete_secret_usecase(deletion).await.is_ok());
    assert_eq!(read(&root, "/app/A").await, None);
    assert_eq!(read(&root, "/app/B").await.unwrap(), b"second");

    let before: SignedVault = from_slice(&before).unwrap();
    let after: SignedVault = from_slice(&fs::read(vault).unwrap()).unwrap();
    assert_eq!(
        before.content.secrets["/app/B"],
        after.content.secrets["/app/B"]
    );
}
