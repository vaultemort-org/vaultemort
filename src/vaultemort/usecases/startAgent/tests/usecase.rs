use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn verifies_a_peer_before_launch_and_restarts_only_for_effective_environment_changes() {
    let dir = tempdir().unwrap();
    let writer = root(&dir.path().join("writer"));
    let owner = identity::parse_token(writer.token.as_deref()).unwrap();
    let worker = identity::issue_for(owner.root, owner.topic.clone(), Vec::new());
    publish(
        &writer,
        vec![
            Operation::AddMember("/app/".into(), identity::id(&worker).to_string()),
            Operation::Set("/app/KEY".into(), "first".into()),
        ],
    )
    .await;
    let reader = TestVault {
        directory: dir.path().join("reader"),
        token: Some(identity::token(&worker)),
        network: Default::default(),
    };
    let socket = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let stop_writer = CancellationToken::new();
    let (listening, mut addresses) = mpsc::unbounded_channel();
    let writer_task = spawn({
        let mut writer = writer.clone();
        writer.network = NetworkConfig {
            bind: vec![socket],
            ..network()
        };
        let stop = stop_writer.clone();
        async move {
            let params = RawParams {
                directory: writer.directory,
                token: writer.token,
                network: writer.network,
                shutdown: stop,
                report: |event| {
                    if let AgentEvent::Listening { address: peer, .. } = event {
                        let _ = listening.send(peer);
                    }
                },
                sync: SyncMode::Live,
                interval: None,
                prefix: None,
                command: Vec::new(),
            };
            start_agent_usecase(params).await
        }
    });
    let peer = timeout(Duration::from_secs(10), addresses.recv())
        .await
        .unwrap()
        .unwrap();
    // Root's P2P endpoint ID matches its unified identity ID.
    assert_eq!(peer.id, identity::id(&owner));

    let log = dir.path().join("starts");
    let start_reader = |stop: CancellationToken| {
        let reader = reader.clone();
        let log = log.clone();
        let peer = EndpointAddr::new(peer.id).with_ip_addr(socket);
        spawn(async move {
            let network = NetworkConfig {
                peers: vec![peer],
                ..network()
            };
            let command = vec![
                "sh".into(),
                "-c".into(),
                "echo \"$KEY\" >> \"$1\"; exec sleep 120".into(),
                "app".into(),
                log.into(),
            ];
            let params = RawParams {
                directory: reader.directory,
                token: reader.token,
                network,
                shutdown: stop,
                report: |_| {},
                sync: SyncMode::Interval,
                interval: Some(Duration::from_millis(350)),
                prefix: Some("/app/".into()),
                command,
            };
            start_agent_usecase(params).await
        })
    };
    let stop_reader = CancellationToken::new();
    let reader_task = start_reader(stop_reader.clone());
    until(|| starts(&log) == "first\n").await;
    let unrelated = publish(
        &writer,
        vec![Operation::Set("/other/KEY".into(), "outside".into())],
    )
    .await;
    until(|| {
        fs::read(reader.directory.join("vaultemort.json"))
            .ok()
            .and_then(|b| from_slice::<SignedVault>(&b).ok())
            .is_some_and(|vault| vault.content.version == unrelated.version)
    })
    .await;
    assert_eq!(starts(&log), "first\n");
    publish(
        &writer,
        vec![Operation::Set("/app/KEY".into(), "next".into())],
    )
    .await;
    until(|| starts(&log) == "first\nnext\n").await;
    stop_reader.cancel();
    stop_writer.cancel();
    assert!(matches!(writer_task.await.unwrap(), Ok(0)));
    assert!(matches!(reader_task.await.unwrap(), Ok(0)));

    let offline = CancellationToken::new();
    let cached = start_reader(offline.clone());
    sleep(Duration::from_millis(750)).await;
    offline.cancel();
    assert!(matches!(
        timeout(Duration::from_secs(5), cached)
            .await
            .unwrap()
            .unwrap(),
        Ok(0)
    ));
    assert_eq!(starts(&log), "first\nnext\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replica_can_reopen_after_shutdown_during_store_initialization() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let stop = CancellationToken::new();
    let task = spawn(start_agent_usecase(agent_request(
        &state,
        stop.clone(),
        |_| {},
    )));
    timeout(Duration::from_secs(10), async {
        while !dir.path().join(".vaultemort/blobs").exists() {
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    stop.cancel();
    assert_eq!(task.await.unwrap().unwrap(), 0);

    let stop = CancellationToken::new();
    let (listening, mut events) = mpsc::unbounded_channel();
    let task = spawn(start_agent_usecase(agent_request(
        &state,
        stop.clone(),
        move |event| {
            if matches!(event, AgentEvent::Listening { .. }) {
                let _ = listening.send(());
            }
        },
    )));
    timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap();
    stop.cancel();
    assert_eq!(task.await.unwrap().unwrap(), 0);
}

#[tokio::test]
async fn enforces_one_agent_and_one_vault_per_directory() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let shutdown = CancellationToken::new();
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let (listening, mut events) = mpsc::unbounded_channel();
    let report = |event| {
        if matches!(event, AgentEvent::Listening { .. }) {
            let _ = listening.send(());
        }
    };
    let agent = start_agent_usecase(agent_request(&state, shutdown.clone(), report));
    let second_start = async {
        timeout(Duration::from_secs(10), events.recv())
            .await
            .unwrap()
            .unwrap();
        let result = start_agent_usecase(agent_request(&state, cancelled.clone(), |_| {})).await;
        shutdown.cancel();
        result
    };

    let (first, second) = join!(agent, second_start);
    assert!(matches!(first, Ok(0)));
    assert!(matches!(
        second,
        Err(UsecaseError::InvalidParams(ParamError::AgentRunning))
    ));

    assert!(matches!(
        start_agent_usecase(agent_request(&state, cancelled.clone(), |_| {})).await,
        Ok(0)
    ));
    let other = root(dir.path());
    assert!(matches!(
        start_agent_usecase(agent_request(&other, cancelled, |_| {})).await,
        Err(UsecaseError::InvalidParams(ParamError::WrongVault))
    ));
}

// support
fn network() -> NetworkConfig {
    NetworkConfig {
        mdns: false,
        dns: false,
        relay: RelayMode::Disabled,
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        probe_port: 0,
        check_timeout: Duration::from_secs(4),
        ..NetworkConfig::default()
    }
}

async fn until(condition: impl Fn() -> bool) {
    timeout(Duration::from_secs(20), async {
        while !condition() {
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("agent condition timed out");
}

fn starts(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn agent_request<F: Fn(AgentEvent) + Sync>(
    vault: &TestVault,
    shutdown: CancellationToken,
    report: F,
) -> RawParams<F> {
    RawParams {
        directory: vault.directory.clone(),
        token: vault.token.clone(),
        network: vault.network.clone(),
        shutdown,
        report,
        sync: SyncMode::Live,
        interval: None,
        prefix: None,
        command: Vec::new(),
    }
}
