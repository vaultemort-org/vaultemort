use super::sync::{check_selected, publish_newer_local_vault};
use super::*;

pub(crate) async fn open_agent(
    directory: &Path,
    member: &Member,
    schedule: Schedule,
    network: NetworkConfig,
) -> Result<Arc<Agent>> {
    let member = member.clone();

    storage::with_lock(directory, move |replica| {
        ensure!(
            storage::matches_topic(replica, &member.topic)?,
            Rejection::WrongVault
        );

        let lease = storage::try_lease(replica, "agent.lock")?.ok_or(Rejection::AgentRunning)?;

        storage::accepted(replica, &member)?;
        storage::bind(replica, &member.topic)?;

        Ok(Arc::new(Agent {
            member,
            network,
            schedule,
            directory: storage::private_path(replica).to_owned(),
            _lease: lease,
        }))
    })
    .await
}

pub(crate) async fn sync_once(
    directory: &Path,
    agent: &Arc<Agent>,
    shutdown: &CancellationToken,
    report: Reporter<'_>,
) -> Result<()> {
    let (verified, _) = watch::channel(false);
    network_session(
        directory.to_owned(),
        agent.clone(),
        shutdown.clone(),
        verified,
        report,
    )
    .await
}

pub(crate) async fn synchronize(
    directory: &Path,
    agent: &Arc<Agent>,
    shutdown: &CancellationToken,
    verified: watch::Sender<bool>,
    report: Reporter<'_>,
) {
    let mut backoff = Duration::from_secs(1);

    while !shutdown.is_cancelled() {
        let result = network_session(
            directory.to_owned(),
            agent.clone(),
            shutdown.clone(),
            verified.clone(),
            report,
        )
        .await;

        if let Err(error) = &result {
            report(AgentEvent::Retry(format!("{error:#}")));
        }

        let delay = match agent.schedule {
            Schedule::Interval(period) => period.unwrap_or(Duration::from_mins(5)),
            Schedule::Live | Schedule::Once => backoff,
        };

        if result.is_ok() {
            backoff = Duration::from_secs(1);
        } else {
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }

        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = time::sleep(delay) => (),
        }
    }
}

// support
async fn network_session(
    directory: PathBuf,
    agent: Arc<Agent>,
    shutdown: CancellationToken,
    verified: watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    let (events, mut receiver) = mpsc::unbounded_channel();

    // A private runtime keeps document writes independent of local readers and releases sockets between checks.
    let check = tokio::task::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        runtime.block_on(connect_sync_and_disconnect(
            &directory,
            &agent,
            &shutdown,
            &verified,
            &|event| {
                let _ = events.send(event);
            },
        ))
    });

    while let Some(event) = receiver.recv().await {
        report(event);
    }

    check.await?
}

async fn connect_sync_and_disconnect(
    directory: &Path,
    agent: &Agent,
    shutdown: &CancellationToken,
    verified: &watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    let lease = storage::with_lock(directory, |replica| {
        storage::try_lease(replica, "mesh.lock")
    })
    .await?;
    let _session = lease.context("another mesh session is broadcasting")?;

    if shutdown.is_cancelled() {
        return Ok(());
    }

    // Opening the persistent blob store is not cancellation-safe. Finish opening
    // so shutdown can close the router before another session reuses the store.
    let mut mesh = net::open(
        &agent.directory,
        agent.member.secret_key.clone(),
        &agent.member.topic,
        &agent.network,
    )
    .await?;

    if shutdown.is_cancelled() {
        return net::close(mesh).await;
    }

    report(AgentEvent::Listening {
        address: net::address(&mesh),
        vault_id: identity::vault_id(&agent.member),
    });

    let deadline = async {
        match agent.schedule {
            Schedule::Live => pending().await,
            Schedule::Interval(_) | Schedule::Once => {
                time::sleep(agent.network.check_timeout).await
            }
        }
    };

    let result = tokio::select! {
        _ = shutdown.cancelled() => Ok(()),
        _ = deadline => Err(anyhow!("no verified peer synchronization before the check deadline")),
        result = watch_document(directory, agent, &mut mesh, verified, report) => result,
    };

    net::close(mesh).await?;
    result
}

async fn watch_document(
    directory: &Path,
    agent: &Agent,
    mesh: &mut Mesh,
    verified: &watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    let mut events = mesh.doc.subscribe().await?;
    let bootstrap = net::bootstrap_peers(&agent.network, agent.member.root, &agent.member.peers);
    let mut peers = net::load_peers(directory, mesh, &bootstrap).await?;
    net::connect(mesh).await?;

    let mut tracker = PublicationTracker::default();
    let mut tick = time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(time::MissedTickBehavior::Skip);

    let mut inspected_peer_selection = false;
    let mut synced_with_peer = false;
    let mut last_verified_hash = None;

    loop {
        tokio::select! {
            event = events.next() => {
                let Some(event) = event else {
                    bail!("iroh document subscription closed");
                };
                match event? {
                    LiveEvent::SyncFinished(sync) => {
                        if sync.result.is_err() {
                            let message = format!("unable to synchronize with {}", sync.peer);
                            report(AgentEvent::Retry(message));
                            continue;
                        }

                        report(AgentEvent::Synced(sync.peer));
                        inspected_peer_selection = true;
                        net::remember_peer(&mut peers, directory, mesh, sync.peer).await?;
                        let published =
                            publish_newer_local_vault(directory, &agent.member, mesh).await?;
                        synced_with_peer = !published;
                        last_verified_hash = None;
                    }
                    LiveEvent::ContentReady { .. }
                    | LiveEvent::InsertRemote { .. }
                    | LiveEvent::PendingContentReady => (),
                    _ => continue,
                }
            }
            Some(peer) = mesh.discovery.next() => {
                net::add_peer(mesh, peer.clone());
                mesh.doc.start_sync(vec![peer]).await?;
                continue;
            }
            _ = tick.tick() => {
                let reconnected = net::reconnect_if_due(&mut peers, directory, mesh).await?;
                if reconnected {
                    // New commands may broadcast offline; replayed edits reconcile with known peers first.
                    let is_isolated = mesh.peers.is_empty() && !agent.network.mdns;
                    let may_broadcast = inspected_peer_selection
                        || is_isolated
                        || storage::with_lock(directory, storage::delivery_requested).await?;

                    if may_broadcast {
                        let published =
                            publish_newer_local_vault(directory, &agent.member, mesh).await?;
                        if published {
                            synced_with_peer = false;
                        }
                    }
                }
            }
        }

        let report_retry = |message| report(AgentEvent::Retry(message));
        let acceptable =
            check_selected(&mut tracker, directory, &agent.member, mesh, report_retry).await?;

        if !acceptable {
            last_verified_hash = None;
            continue;
        }

        if !synced_with_peer {
            continue;
        }

        if !*verified.borrow() {
            verified.send_replace(true);
        }

        let accepted_hash = tracker.checked.as_ref().map(|(hash, _, _)| *hash);

        if accepted_hash != last_verified_hash {
            report(AgentEvent::Verified);
            last_verified_hash = accepted_hash;
        }

        if matches!(agent.schedule, Schedule::Interval(_) | Schedule::Once) {
            return Ok(());
        }
    }
}
