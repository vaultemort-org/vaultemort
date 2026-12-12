use super::sync::{check_selected, publish_newer_local_vault};
use super::*;
use std::collections::HashSet;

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
    .await?;
    if matches!(agent.schedule, Schedule::Confirm(_)) && shutdown.is_cancelled() {
        bail!("publication confirmation cancelled");
    }
    Ok(())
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
            Schedule::Live | Schedule::Once | Schedule::Confirm(_) => backoff,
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

    let live = matches!(agent.schedule, Schedule::Live);
    let check_timeout = agent.network.check_timeout;
    let result = tokio::select! {
        _ = shutdown.cancelled() => Ok(()),
        _ = time::sleep(check_timeout), if !live => {
            Err(anyhow!("no verified peer synchronization before the check deadline"))
        }
        result = watch_document(directory, agent, &mut mesh, verified, report) => result,
    };

    if result.is_ok() && !live {
        let confirmation_window = check_timeout.min(Duration::from_secs(1));
        tokio::select! {
            _ = time::sleep(confirmation_window) => (),
            _ = shutdown.cancelled() => (),
        }
    }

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

    let connected_by_announcement = matches!(agent.schedule, Schedule::Confirm(_))
        && publish_newer_local_vault(directory, &agent.member, mesh).await?;

    if !connected_by_announcement {
        net::connect(mesh).await?;
    }

    let mut tracker = PublicationTracker::default();
    let mut tick = time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(time::MissedTickBehavior::Skip);

    let mut inspected_peer_selection = false;
    let mut synced_with_peer = false;
    let mut last_verified_hash = None;
    let mut peer_confirmations = JoinSet::new();
    let mut pending = HashSet::new();
    let mut failed_peers = HashSet::new();
    let mut peer_confirmation = None;

    loop {
        tokio::select! {
            Some(result) = peer_confirmations.join_next() => {
                let (peer, hash, confirmation) = result?;
                pending.remove(&(peer, hash));
                match confirmation {
                    Ok(()) => peer_confirmation = Some((peer, hash)),
                    Err(error) => report(AgentEvent::Retry(format!("confirmation from {peer}: {error:#}"))),
                }
            }
            event = events.next() => {
                let Some(event) = event else {
                    bail!("iroh document subscription closed");
                };
                match event? {
                    LiveEvent::SyncFinished(sync) => {
                        if let Schedule::Confirm(hash) = agent.schedule {
                            request_confirmation(mesh, sync.peer, hash, &mut pending, &mut peer_confirmations);
                        }
                        if let Err(error) = sync.result {
                            if matches!(agent.schedule, Schedule::Once) {
                                failed_peers.insert(sync.peer);
                            }
                            let message = format!("unable to synchronize with {}: {error}", sync.peer);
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
        let accepted_hash =
            check_selected(&mut tracker, directory, &agent.member, mesh, report_retry).await?;

        if *mesh.accepted.borrow() != accepted_hash {
            mesh.accepted.send_replace(accepted_hash);
        }
        let Some(hash) = accepted_hash else {
            last_verified_hash = None;
            continue;
        };

        let confirmed_peer = peer_confirmation
            .filter(|(_, confirmed_hash)| *confirmed_hash == hash)
            .map(|(peer, _)| peer);

        let ready = match agent.schedule {
            Schedule::Confirm(expected) => {
                ensure!(hash == expected, crate::PublishError::StaleDraft);
                confirmed_peer.is_some()
            }
            Schedule::Once if !synced_with_peer => {
                let Some(peer) = confirmed_peer else {
                    for peer in failed_peers.drain() {
                        request_confirmation(
                            mesh,
                            peer,
                            hash,
                            &mut pending,
                            &mut peer_confirmations,
                        );
                    }
                    continue;
                };

                report(AgentEvent::Synced(peer));
                net::remember_peer(&mut peers, directory, mesh, peer).await?;
                true
            }
            _ => synced_with_peer,
        };
        if !ready {
            continue;
        }

        if !*verified.borrow() {
            verified.send_replace(true);
        }

        if accepted_hash != last_verified_hash {
            report(AgentEvent::Verified);
            last_verified_hash = accepted_hash;
        }

        if !matches!(agent.schedule, Schedule::Live) {
            return Ok(());
        }
    }
}

fn request_confirmation(
    mesh: &Mesh,
    peer: EndpointId,
    hash: Hash,
    pending: &mut HashSet<(EndpointId, Hash)>,
    confirmations: &mut JoinSet<(EndpointId, Hash, Result<()>)>,
) {
    if pending.insert((peer, hash)) {
        let confirmation = net::wait_for_confirmation(mesh, peer, hash);
        confirmations.spawn(async move { (peer, hash, confirmation.await) });
    }
}
