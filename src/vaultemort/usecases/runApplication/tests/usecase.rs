use super::*;

#[tokio::test]
async fn rejects_a_missing_command_before_watching_for_a_vault() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let request = RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::default(),
        path: "/app/".into(),
        command: Vec::new(),
    };
    let result = run_application_usecase(request).await;
    assert!(matches!(
        result,
        Err(UsecaseError::InvalidParams(ParamError::InvalidCommand))
    ));
    assert!(!dir.path().join("vaultemort.json.lock").exists());
}

#[tokio::test]
async fn stops_the_running_application_when_a_replacement_vault_is_unreadable() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    publish(&state, vec![]).await;
    let pid_file = dir.path().join("child.pid");
    let request = RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::default(),
        path: "/".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            "echo $$ > \"$1\"; exec sleep 30".into(),
            "app".into(),
            pid_file.clone().into(),
        ],
    };

    let replace_vault = async {
        let child = loop {
            let text = fs::read_to_string(&pid_file).unwrap_or_default();
            if let Ok(pid) = text.trim().parse() {
                break Pid::from_raw(pid);
            }
            sleep(Duration::from_millis(20)).await;
        };
        let replacement = dir.path().join("replacement.json");
        fs::write(&replacement, "{}").unwrap();
        fs::rename(replacement, dir.path().join("vaultemort.json")).unwrap();
        child
    };
    let run = run_application_usecase(request);
    let (child, outcome) = timeout(Duration::from_secs(10), async { join!(replace_vault, run) })
        .await
        .expect("the supervisor should stop after the invalid refresh");
    assert!(matches!(outcome, Err(UsecaseError::Failure(_))));
    assert_eq!(killpg(child, None), Err(Errno::ESRCH));
}
