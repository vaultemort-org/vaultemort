use super::*;

pub(super) async fn run() -> UsecaseResult<i32> {
    let (cli, operations) = arguments::parse();

    let Some(command) = cli.command else {
        Cli::command()
            .print_long_help()
            .map_err(anyhow::Error::from)?;
        return Ok(0);
    };

    let directory = cli.dir;
    let network = network_config(cli.network);
    let token = env::var("VAULTEMORT_TOKEN").ok();

    let publication = match command {
        Command::GenerateAdmin => {
            let peers = network.peers.into_iter().map(|addr| addr.id).collect();
            let admin = generate_admin_usecase(GenerateAdmin { token, peers })?;

            print_member(&admin);
            return Ok(0);
        }

        Command::GenerateMemberId { add_to } => {
            let member = generate_member_id_usecase(GenerateMemberId {
                directory,
                network,
                token,
                add_to,
            })
            .await?;

            print_member(&member);
            return Ok(0);
        }

        Command::Admins => {
            let admins = list_admins_usecase(ListAdmins { directory, token }).await?;

            for id in admins {
                println!("{id}");
            }

            return Ok(0);
        }

        Command::Members => {
            let members = list_members_usecase(ListMembers { directory, token }).await?;

            for (prefix, id) in members {
                println!("{prefix} {id}");
            }

            return Ok(0);
        }

        Command::Secrets => {
            let paths = list_secret_paths_usecase(ListSecretPaths { directory, token }).await?;

            for path in paths {
                println!("{path}");
            }

            return Ok(0);
        }

        Command::Get { sync, path } => {
            if sync {
                let stop = sync_replica(directory.clone(), network, token.clone()).await?;

                if stop.is_cancelled() {
                    return Ok(STOPPED_BY_SIGNAL);
                }
            }

            let value = get_secret_usecase(GetSecret {
                directory,
                token,
                path,
            })
            .await?;

            io::stdout()
                .lock()
                .write_all(&value)
                .map_err(anyhow::Error::from)?;

            return Ok(0);
        }

        Command::Run {
            prefix,
            shell_command,
        } => {
            let command = vec!["/bin/sh".into(), "-c".into(), shell_command.into()];
            let stop = shutdown_signal()?;

            let status = run_application_usecase(RunApplication {
                directory,
                token,
                prefix,
                command,
                shutdown: stop.clone(),
            })
            .await?;

            return Ok(child_status(&stop, status));
        }

        Command::Agent {
            sync,
            interval,
            prefix,
            command,
        } => {
            let sync = match sync {
                Mode::Live => SyncMode::Live,
                Mode::Interval => SyncMode::Interval,
            };
            let stop = shutdown_signal()?;

            let status = start_agent_usecase(StartAgent {
                directory,
                network,
                token,
                interval,
                sync,
                prefix,
                command,
                shutdown: stop.clone(),
                report: report_agent_event,
            })
            .await?;

            return Ok(child_status(&stop, status));
        }

        Command::Sync => {
            sync_replica(directory, network, token).await?;
            return Ok(0);
        }

        Command::AddAdmin { id } => {
            add_admin_usecase(AddAdmin {
                directory,
                token,
                network,
                id,
            })
            .await?
        }

        Command::RemoveAdmin { id } => {
            remove_admin_usecase(RemoveAdmin {
                directory,
                token,
                network,
                id,
            })
            .await?
        }

        Command::AddMember { prefix, id } => {
            add_member_usecase(AddMember {
                directory,
                token,
                network,
                prefix,
                id,
            })
            .await?
        }

        Command::RemoveMember { prefix, id } => {
            remove_member_usecase(RemoveMember {
                directory,
                token,
                network,
                prefix,
                id,
            })
            .await?
        }

        Command::Delete { path } => {
            delete_secret_usecase(DeleteSecret {
                directory,
                token,
                network,
                path,
            })
            .await?
        }

        Command::Publish(options) => {
            publish_vault_usecase(PublishVault {
                confirm: !options.no_confirm,
                report: report_agent_event,
                directory,
                token,
                network,
                operations,
                expected_version: None,
            })
            .await?
        }
    };

    println!("published {}", publication.version);
    Ok(0)
}

// support
async fn sync_replica(
    directory: PathBuf,
    network: NetworkConfig,
    token: Option<String>,
) -> UsecaseResult<CancellationToken> {
    let stop = shutdown_signal()?;

    sync_vault_usecase(SyncVault {
        confirm: None,
        directory,
        network,
        token,
        shutdown: stop.clone(),
        report: report_agent_event,
    })
    .await?;

    Ok(stop)
}

fn child_status(stop: &CancellationToken, status: i32) -> i32 {
    if status == 0 && stop.is_cancelled() {
        return STOPPED_BY_SIGNAL;
    }

    status
}

pub(super) fn print_member(member: &Member) {
    println!(
        "ID={}\nVAULTEMORT_TOKEN={}",
        identity::id(member),
        identity::token(member)
    );
}

fn shutdown_signal() -> anyhow::Result<CancellationToken> {
    let cancel = CancellationToken::new();
    let signal_token = cancel.clone();

    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;

    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => (),
            _ = interrupt.recv() => (),
            _ = hangup.recv() => (),
        }
        signal_token.cancel();
    });

    Ok(cancel)
}

fn report_agent_event(event: AgentEvent) {
    match event {
        AgentEvent::Listening { address, vault_id } => {
            eprintln!("id: {}", address.id);
            eprintln!("vault: {vault_id}");
        }
        AgentEvent::Synced(peer) => eprintln!("synced with: {peer}"),
        AgentEvent::Verified => eprintln!("peer synchronization verified"),
        AgentEvent::Retry(reason) => eprintln!("synchronization: {reason}"),
    }
}
