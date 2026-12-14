use super::*;

pub(crate) async fn check_sync_timeout(
    storage: &Storage,
    options: &SyncOptions,
    requested: bool,
) -> Result<()> {
    let needs_sync = requested || is_empty_memory(storage).await?;
    if needs_sync && options.network.check_timeout.is_zero() {
        return Err(Rejection::InvalidDuration.into());
    }

    Ok(())
}

pub(crate) async fn sync_if_empty(
    storage: &Storage,
    member: &Member,
    options: &SyncOptions,
) -> Result<()> {
    check_sync_timeout(storage, options, false).await?;

    if is_empty_memory(storage).await? {
        refresh(storage, member, options).await?;
    }

    Ok(())
}

pub(crate) async fn refresh(
    storage: &Storage,
    member: &Member,
    options: &SyncOptions,
) -> Result<()> {
    let agent = open_agent(storage, member, Schedule::Once, options.network.clone()).await?;
    sync_once(storage, &agent, &options.shutdown, options.report.as_ref()).await?;

    ensure!(!options.shutdown.is_cancelled(), SyncError::Cancelled);
    Ok(())
}

pub(crate) async fn open_agent(
    storage: &Storage,
    member: &Member,
    schedule: Schedule,
    network: NetworkConfig,
) -> Result<Arc<Agent>> {
    let Some(claim) = storage::claim(storage, Role::Agent).await? else {
        return Err(Rejection::AgentRunning.into());
    };

    let accepted = read_accepted(storage, member).await?;
    let needs_initial_sync = matches!(storage, Storage::Memory(_)) && accepted.is_none();

    let agent = Agent {
        needs_initial_sync,
        member: member.clone(),
        network,
        schedule,
        _claim: claim,
    };

    let agent = Arc::new(agent);
    Ok(agent)
}

pub(crate) async fn sync_once(
    storage: &Storage,
    agent: &Arc<Agent>,
    shutdown: &CancellationToken,
    report: Reporter<'_>,
) -> Result<()> {
    let (verified, _) = watch::channel(false);
    network_session(
        storage.to_owned(),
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
    storage: &Storage,
    agent: &Arc<Agent>,
    shutdown: &CancellationToken,
    verified: watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    let mut backoff = Duration::from_secs(1);

    while !shutdown.is_cancelled() {
        let result = network_session(
            storage.to_owned(),
            agent.clone(),
            shutdown.clone(),
            verified.clone(),
            report,
        )
        .await;

        if result.is_err() && agent.needs_initial_sync && !*verified.borrow() {
            return result;
        }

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
            _ = shutdown.cancelled() => return Ok(()),
            _ = time::sleep(delay) => (),
        }
    }

    Ok(())
}

// support
async fn is_empty_memory(storage: &Storage) -> Result<bool> {
    let in_memory = matches!(storage, Storage::Memory(_));

    let empty = in_memory && !storage::has_state(storage).await?;
    Ok(empty)
}

async fn network_session(
    storage: Storage,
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
            &storage,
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
    storage: &Storage,
    agent: &Agent,
    shutdown: &CancellationToken,
    verified: &watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    if shutdown.is_cancelled() {
        return Ok(());
    }

    let mut mesh = net::open(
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
            Err(sync_timeout(agent))
        }
        result = watch_document(storage, agent, &mut mesh, verified, report) => result,
    };

    // A receiving peer stays online briefly so the publisher can fetch its confirmation.
    if result.is_ok() && matches!(agent.schedule, Schedule::Once | Schedule::Interval(_)) {
        let confirmation_window = check_timeout.min(Duration::from_secs(1));
        tokio::select! {
            _ = time::sleep(confirmation_window) => (),
            _ = shutdown.cancelled() => (),
        }
    }

    net::close(mesh).await?;
    result
}

fn sync_timeout(agent: &Agent) -> anyhow::Error {
    let error = anyhow!("no verified peer synchronization before the check deadline");

    if agent.needs_initial_sync {
        return error.context(SyncError::MissingPeer);
    }

    error
}

async fn watch_document(
    storage: &Storage,
    agent: &Agent,
    mesh: &mut Mesh,
    verified: &watch::Sender<bool>,
    report: Reporter<'_>,
) -> Result<()> {
    let startup = time::sleep(agent.network.check_timeout);
    tokio::pin!(startup);
    let live_memory = agent.needs_initial_sync && matches!(agent.schedule, Schedule::Live);

    let mut events = mesh.doc.subscribe().await?;
    let bootstrap = net::bootstrap_peers(&agent.network, agent.member.root, &agent.member.peers);
    let mut peers = net::load_peers(mesh, &bootstrap).await;

    let connected_by_announcement = matches!(agent.schedule, Schedule::Confirm(_))
        && publish_newer_local_vault(storage, &agent.member, mesh).await?;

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
            _ = &mut startup, if live_memory && !*verified.borrow() => {
                return Err(sync_timeout(agent));
            }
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
                            let message = format!("unable to synchronize with {}: {error}", sync.peer);
                            report(AgentEvent::Retry(message));
                            if !matches!(agent.schedule, Schedule::Once) {
                                continue;
                            }

                            // Try confirmation in this iteration, even for deadlines shorter than a tick.
                            failed_peers.insert(sync.peer);
                        } else {
                            report(AgentEvent::Synced(sync.peer));
                            inspected_peer_selection = true;
                            net::remember_peer(mesh, sync.peer).await;
                            let published =
                                publish_newer_local_vault(storage, &agent.member, mesh).await?;
                            synced_with_peer = !published;
                            last_verified_hash = None;
                        }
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
                net::reconnect_if_due(&mut peers, mesh).await?;

                let isolated = mesh.peers.is_empty() && !agent.network.mdns;
                if (inspected_peer_selection || isolated)
                    && publish_local_change(storage, &agent.member, mesh).await?
                {
                    synced_with_peer = false;
                }
            }
        }

        let report_retry = |message| report(AgentEvent::Retry(message));
        let mut accepted_hash =
            check_selected(&mut tracker, storage, &agent.member, mesh, report_retry).await?;

        let can_confirm_local = matches!(agent.schedule, Schedule::Once)
            && !synced_with_peer
            && (!failed_peers.is_empty() || peer_confirmation.is_some());

        if accepted_hash.is_none() && can_confirm_local {
            accepted_hash = local_hash_for_confirmation(storage, &agent.member, mesh).await?;
        }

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
                net::remember_peer(mesh, peer).await;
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

async fn publish_local_change(storage: &Storage, member: &Member, mesh: &Mesh) -> Result<bool> {
    let revision = storage::revision(storage).await?;
    if revision.is_none() || revision == *mesh.accepted.borrow() {
        return Ok(false);
    }

    let published = publish_newer_local_vault(storage, member, mesh).await?;
    Ok(published)
}

// A confirmation-only peer can attest to the local vault only when no document is selected.
async fn local_hash_for_confirmation(
    storage: &Storage,
    member: &Member,
    mesh: &Mesh,
) -> Result<Option<Hash>> {
    if net::selected_hash(mesh).await?.is_some() {
        return Ok(None);
    }

    let accepted = read_accepted(storage, member).await?;

    let hash = accepted.map(|local| Hash::new(local.bytes));
    Ok(hash)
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
