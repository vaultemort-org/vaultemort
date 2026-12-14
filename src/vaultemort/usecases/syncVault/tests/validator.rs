use super::*;

mod when_opening_a_replica {
    use super::*;

    #[tokio::test]
    async fn it_rejects_bad_credentials_zero_timeout_and_wrong_vault() {
        let dir = tempdir().unwrap();

        let bad_token = RawParams {
            confirm: None,
            token: None,
            storage: Storage::file(dir.path().join("vaultemort.json")),
            sync: SyncOptions::default(),
        };
        assert_eq!(
            rejection(parse_params(bad_token).await),
            ParamError::InvalidToken
        );

        let owner = root(dir.path());
        let zero_timeout = RawParams {
            confirm: None,
            token: owner.token.clone(),
            storage: Storage::file(dir.path().join("vaultemort.json")),
            sync: SyncOptions::new(NetworkConfig {
                check_timeout: Duration::ZERO,
                ..owner.network.clone()
            }),
        };
        assert_eq!(
            rejection(parse_params(zero_timeout).await),
            ParamError::InvalidDuration
        );

        publish(&owner, vec![Operation::Set("/app/KEY".into(), "v1".into())]).await;
        let other_dir = tempdir().unwrap();
        let foreign = root(other_dir.path());
        let wrong_vault = RawParams {
            confirm: None,
            token: foreign.token.clone(),
            storage: Storage::file(dir.path().join("vaultemort.json")),
            sync: SyncOptions::new(foreign.network.clone()),
        };
        assert_eq!(
            rejection(parse_params(wrong_vault).await),
            ParamError::WrongVault
        );
    }
}
