use super::*;

mod when_starting_an_agent {
    use super::*;

    #[tokio::test]
    async fn it_checks_the_command_and_interval_before_binding_a_vault() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        let mut params = raw_params(&state);
        params.path = Some("/app/".into());
        assert_eq!(
            rejection(parse_params(params).await),
            ParamError::InvalidCommand
        );
        assert_eq!(
            rejection(
                parse_params(RawParams {
                    mode: SyncMode::Interval,
                    interval: Some(Duration::ZERO),
                    ..raw_params(&state)
                })
                .await
            ),
            ParamError::InvalidDuration
        );
        assert!(!dir.path().join("vaultemort.json.lock").exists());
    }
}

mod when_validation_succeeds {
    use super::*;

    #[tokio::test]
    async fn it_accepts_repeated_requests_without_creating_a_replica_or_holding_a_lease() {
        let dir = tempdir().unwrap();
        let directory = dir.path().join("absent");
        let state = root(&directory);
        let request = || RawParams {
            mode: SyncMode::Interval,
            interval: None,
            path: Some("/app/".into()),
            command: vec!["true".into()],
            ..raw_params(&state)
        };

        let first = parse_params(request()).await.unwrap();
        let second = parse_params(request()).await.unwrap();

        assert_eq!(first.application.unwrap().path, "/app/");
        assert_eq!(second.application.unwrap().path, "/app/");
        assert!(!directory.exists());
    }
}

// support
fn raw_params(vault: &TestVault) -> RawParams {
    RawParams {
        storage: Storage::file(&vault.vault_file),
        token: vault.token.clone(),
        sync: SyncOptions::new(vault.network.clone()),
        mode: SyncMode::Live,
        interval: None,
        path: None,
        command: Vec::new(),
    }
}
