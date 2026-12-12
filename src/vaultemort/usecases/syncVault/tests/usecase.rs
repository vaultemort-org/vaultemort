use super::*;

#[tokio::test]
async fn syncs_once_from_a_peer_and_exits() {
    let seed_dir = tempdir().unwrap();
    let client_dir = tempdir().unwrap();

    let owner = root(seed_dir.path());
    let worker = new_signer(&owner);
    publish(
        &owner,
        vec![
            Operation::Set("/app/KEY".into(), "from-seed".into()),
            Operation::AddMember("/app/".into(), worker.id.clone()),
        ],
    )
    .await;

    let seed_stop = CancellationToken::new();
    let (addr_tx, mut addr_rx) = mpsc::unbounded_channel();
    let seed_params = start_agent::RawParams {
        token: owner.token.clone(),
        directory: seed_dir.path().to_owned(),
        network: owner.network.clone(),
        shutdown: seed_stop.clone(),
        report: move |event| {
            if let AgentEvent::Listening { address: addr, .. } = event {
                let _ = addr_tx.send(addr);
            }
        },
        sync: SyncMode::Live,
        interval: None,
        prefix: None,
        command: Vec::new(),
    };
    let seed_task = tokio::spawn(start_agent_usecase(seed_params));
    let seed_addr = timeout(Duration::from_secs(5), addr_rx.recv())
        .await
        .unwrap()
        .unwrap();

    let seed_id = seed_addr.id;
    let mut client_network = owner.network.clone();
    client_network.peers = vec![seed_addr];
    let (reported, mut reports) = mpsc::unbounded_channel();
    let outcome = sync_vault_usecase(RawParams {
        confirm: None,
        token: worker.state.token.clone(),
        directory: client_dir.path().to_owned(),
        network: client_network,
        shutdown: CancellationToken::new(),
        report: move |event| {
            let _ = reported.send(event);
        },
    })
    .await;
    assert!(outcome.is_ok(), "{outcome:?}");

    let owner_member = identity::parse_token(owner.token.as_deref()).unwrap();
    let mut listening_vault_ids = Vec::new();
    let mut synced_peers = Vec::new();
    while let Ok(event) = reports.try_recv() {
        match event {
            AgentEvent::Listening { vault_id, .. } => listening_vault_ids.push(vault_id),
            AgentEvent::Synced(peer) => synced_peers.push(peer),
            AgentEvent::Verified | AgentEvent::Retry(_) => (),
        }
    }
    assert_eq!(listening_vault_ids, vec![identity::vault_id(&owner_member)]);
    assert!(synced_peers.contains(&seed_id));

    let client_state = TestVault {
        directory: client_dir.path().to_owned(),
        ..worker.state.clone()
    };
    assert_eq!(
        read(&client_state, "/app/KEY").await,
        Some(b"from-seed".to_vec())
    );

    seed_stop.cancel();
    assert!(matches!(seed_task.await.unwrap(), Ok(0)));
}

#[tokio::test]
async fn publisher_receives_confirmation_before_one_shot_peer_disconnects() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let owner = root(&dir.path().join("owner"));
    let peer = new_signer(&owner).state;
    let publication = publish(&owner, vec![]).await;

    let (addresses, mut listening) = mpsc::unbounded_channel();
    let publisher = sync_vault_usecase(RawParams {
        confirm: Some(publication.hash),
        token: owner.token,
        directory: owner.directory,
        network: owner.network,
        shutdown: CancellationToken::new(),
        report: move |event| {
            if let AgentEvent::Listening { address, .. } = event {
                let _ = addresses.send(address);
            }
        },
    });

    let receiver = async {
        let publisher_address = listening.recv().await.expect("publisher started");
        let mut network = peer.network;
        network.peers = vec![publisher_address];

        sync_vault_usecase(RawParams {
            confirm: None,
            token: peer.token,
            directory: dir.path().join("peer"),
            network,
            shutdown: CancellationToken::new(),
            report: |event| eprintln!("receiver: {event:?}"),
        })
        .await
    };

    tokio::try_join!(publisher, receiver)?;
    Ok(())
}
