use super::*;

mod when_supervising_an_application {
    use super::*;

    #[tokio::test]
    async fn it_waits_for_readiness_and_stops_the_process_group_on_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let state = root(dir.path());
        publish(
            &state,
            vec![Operation::Set("/app/KEY".into(), "value".into())],
        )
        .await;
        let member = identity::parse_token(state.token.as_deref()).unwrap();

        let started = dir.path().join("started");
        let app = Application {
            path: "/app/".into(),
            command: vec![
                "sh".into(),
                "-c".into(),
                "echo \"$$ $KEY\" > \"$1\"; exec sleep 30".into(),
                "app".into(),
                started.clone().into(),
            ],
        };
        let (ready_tx, ready) = watch::channel(false);
        let shutdown = CancellationToken::new();

        let operator = async {
            sleep(Duration::from_millis(600)).await;
            let started_before_ready = started.exists();

            ready_tx.send_replace(true);
            let line = loop {
                let text = fs::read_to_string(&started).unwrap_or_default();
                if text.ends_with('\n') {
                    break text;
                }
                sleep(Duration::from_millis(20)).await;
            };

            shutdown.cancel();
            (started_before_ready, line)
        };
        let storage = Storage::file(&state.vault_file);
        let supervisor = supervise(&storage, &member, app, ready, shutdown.clone(), None);

        let both = async { tokio::join!(operator, supervisor) };
        let ((started_before_ready, line), status) = timeout(Duration::from_secs(15), both)
            .await
            .expect("the application should start and stop");

        assert!(!started_before_ready);
        assert_eq!(status.unwrap(), 0);
        let (pid, key) = line.trim().split_once(' ').unwrap();
        assert_eq!(key, "value");
        let group = Pid::from_raw(pid.parse().unwrap());
        assert_eq!(killpg(group, None), Err(Errno::ESRCH));
    }
}
