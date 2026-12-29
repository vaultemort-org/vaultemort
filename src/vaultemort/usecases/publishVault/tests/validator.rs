use super::*;

mod when_credentials_are_invalid {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_request_before_opening_a_draft() {
        let dir = tempdir().unwrap();
        let mut state = root(&dir.path().join("absent"));
        let params = |state: &TestVault| RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            operations: vec![],
            confirm: false,
            expected_version: None,
        };
        let valid = params(&state);
        state.token = Some("invalid".into());
        assert_eq!(
            rejection(parse_params(params(&state)).await),
            ParamError::InvalidToken
        );
        state.token = None;
        assert_eq!(
            rejection(parse_params(params(&state)).await),
            ParamError::InvalidToken
        );
        assert!(!state.vault_file.parent().unwrap().exists());
        assert!(parse_params(valid).await.is_ok());
        assert!(!state.vault_file.exists());
    }
}

mod when_validating_a_batch {
    use super::*;

    #[tokio::test]
    async fn it_checks_each_operation() {
        let valid_id = identity::id(&identity::issue_root()).to_string();
        let dir = tempdir().unwrap();
        let root = root(&dir.path().join("absent"));
        let batch = |last| RawParams {
            storage: Storage::file(&root.vault_file),
            token: root.token.clone(),
            sync: SyncOptions::new(root.network.clone()),
            operations: vec![Operation::Set("/app/KEY".into(), "first".into()), last],
            confirm: false,
            expected_version: None,
        };
        for (operation, error) in [
            (
                Operation::Set("relative".into(), "bad".into()),
                ParamError::InvalidPath,
            ),
            (
                Operation::Delete("/bad/../path".into()),
                ParamError::InvalidPath,
            ),
            (
                Operation::AddMember("/app/".into(), "not-an-id".into()),
                ParamError::InvalidId,
            ),
            (
                Operation::RemoveMember("app".into(), valid_id),
                ParamError::InvalidPath,
            ),
            (
                Operation::SetMetadata("invalid key".into(), "value".into()),
                ParamError::InvalidMetadataKey,
            ),
            (
                Operation::SetMetadata("secret:/app/KEY::note".into(), "value".into()),
                ParamError::InvalidMetadataKey,
            ),
            (
                Operation::SetMetadata("secret:/app/KEY:note".into(), "   ".into()),
                ParamError::InvalidMetadataValue,
            ),
            (
                Operation::RemoveMetadata("".into()),
                ParamError::InvalidMetadataKey,
            ),
        ] {
            assert_eq!(rejection(parse_params(batch(operation)).await), error);
        }

        assert!(!root.vault_file.parent().unwrap().exists());
        assert!(
            parse_params(batch(Operation::Delete("/app/KEY".into())))
                .await
                .is_ok()
        );
    }
}

mod when_confirmation_has_no_timeout {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_request_before_opening_the_vault() {
        let dir = tempdir().unwrap();
        let mut owner = root(&dir.path().join("owner"));
        owner.network.check_timeout = Duration::ZERO;
        let raw_params = RawParams {
            confirm: true,
            token: owner.token,
            storage: Storage::file(&owner.vault_file),
            sync: SyncOptions::new(owner.network),
            operations: vec![],
            expected_version: None,
        };

        let result = parse_params(raw_params).await;

        assert_eq!(rejection(result), ParamError::InvalidDuration);
        assert!(!owner.vault_file.parent().unwrap().exists());
    }
}

mod when_memory_confirmation_is_disabled {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_request_before_connecting() {
        let owner = identity::issue_root();
        let params = RawParams {
            storage: Storage::memory(),
            token: Some(identity::token(&owner)),
            sync: SyncOptions::default(),
            operations: vec![],
            confirm: false,
            expected_version: None,
        };

        let result = parse_params(params).await;

        assert_eq!(rejection(result), ParamError::MemoryConfirmation);
    }
}
