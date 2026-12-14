use super::*;

#[tokio::test]
async fn checks_the_path_before_the_credentials() {
    let dir = tempdir().unwrap();
    let request = |path: &str| RawParams {
        storage: Storage::file(dir.path().join("vaultemort.json")),
        token: None,
        sync: SyncOptions::default(),
        refresh: false,
        path: path.into(),
    };

    assert_eq!(
        rejection(parse_params(request("/app/../A")).await),
        ParamError::InvalidPath
    );
    assert_eq!(
        rejection(parse_params(request("/app/A")).await),
        ParamError::InvalidToken
    );
}

#[tokio::test]
async fn accepts_the_same_request_repeatedly_without_touching_the_directory() {
    let dir = tempdir().unwrap();
    let directory = dir.path().join("absent");
    let state = root(&directory);
    let request = || RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        refresh: true,
        path: "/app/A".into(),
    };

    assert!(parse_params(request()).await.is_ok());
    assert!(parse_params(request()).await.is_ok());

    assert!(!directory.exists());
}

#[tokio::test]
async fn rejects_a_file_bound_to_another_vault() {
    let dir = tempdir().unwrap();
    let owner = root(dir.path());
    publish(&owner, vec![]).await;
    let other = root(dir.path());

    let result = parse_params(RawParams {
        storage: Storage::file(&other.vault_file),
        token: other.token.clone(),
        sync: SyncOptions::new(other.network.clone()),
        refresh: false,
        path: "/app/KEY".into(),
    })
    .await;

    assert_eq!(rejection(result), ParamError::WrongVault);
}

#[tokio::test]
async fn rejects_a_zero_check_timeout_only_when_syncing() {
    let dir = tempdir().unwrap();
    let mut state = root(dir.path());
    state.network.check_timeout = Duration::ZERO;
    let request = |refresh| RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        refresh,
        path: "/app/KEY".into(),
    };

    assert_eq!(
        rejection(parse_params(request(true)).await),
        ParamError::InvalidDuration
    );

    let memory = RawParams {
        storage: Storage::memory(),
        ..request(false)
    };
    assert_eq!(
        rejection(parse_params(memory).await),
        ParamError::InvalidDuration
    );

    assert!(parse_params(request(false)).await.is_ok());
}
