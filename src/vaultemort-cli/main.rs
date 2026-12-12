use super::*;

pub(super) async fn run() -> ExitCode {
    let mut matches = Cli::command().get_matches();
    let operations = matches
        .subcommand_matches("publish")
        .map(publish_operations_in_argument_order)
        .unwrap_or_default();
    let cli = Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.exit());

    match dispatch(cli, operations).await {
        Ok(status) => ExitCode::from(status as u8),
        Err(UsecaseError::InvalidParams(error)) => {
            eprintln!("vaultemort: {error}");
            ExitCode::from(INVALID_INPUT)
        }
        Err(UsecaseError::Failure(error)) => {
            let error = if let Some(registration) =
                error.downcast_ref::<generate_member_id::RegistrationFailure>()
            {
                print_member(&registration.member);
                &registration.error
            } else {
                &error
            };
            eprintln!("vaultemort: {error:#}");
            ExitCode::from(FAILED)
        }
    }
}

async fn dispatch(cli: Cli, operations: Vec<Operation>) -> UsecaseResult<i32> {
    let Some(command) = cli.command else {
        Cli::command()
            .print_long_help()
            .map_err(anyhow::Error::from)?;
        return Ok(0);
    };

    let directory = cli.dir;
    let network = network_config(cli.network);
    let token = env::var("VAULTEMORT_TOKEN").ok();

    match command {
        Command::GenerateAdmin => {
            let peers = network.peers.into_iter().map(|addr| addr.id).collect();
            let params = generate_admin::RawParams { token, peers };
            let admin = generate_admin_usecase(params)?;
            print_member(&admin);
        }
        Command::GenerateMemberId { add_to } => {
            let params = generate_member_id::RawParams {
                directory,
                network,
                token,
                add_to,
            };
            let member = generate_member_id_usecase(params).await?;
            print_member(&member);
        }
        Command::Admins => {
            let params = list_admins::RawParams { directory, token };
            let admins = list_admins_usecase(params).await?;
            for id in admins {
                println!("{id}");
            }
        }
        Command::AddAdmin { id } => {
            let params = add_admin::RawParams {
                directory,
                token,
                network,
                id,
            };
            let publication = add_admin_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::RemoveAdmin { id } => {
            let params = remove_admin::RawParams {
                directory,
                token,
                network,
                id,
            };
            let publication = remove_admin_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::Members => {
            let params = list_members::RawParams { directory, token };
            let members = list_members_usecase(params).await?;
            print_pairs(members);
        }
        Command::AddMember { prefix, id } => {
            let params = add_member::RawParams {
                directory,
                token,
                network,
                prefix,
                id,
            };
            let publication = add_member_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::RemoveMember { prefix, id } => {
            let params = remove_member::RawParams {
                directory,
                token,
                network,
                prefix,
                id,
            };
            let publication = remove_member_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::Publish(_) => {
            let params = publish_vault::RawParams {
                directory,
                token,
                network,
                operations,
                expected_version: None,
            };
            let publication = publish_vault_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::Delete { path } => {
            let params = delete_secret::RawParams {
                directory,
                token,
                network,
                path,
            };
            let publication = delete_secret_usecase(params).await?;
            println!("published {}", publication.version);
        }
        Command::Secrets => {
            let params = list_secret_paths::RawParams { directory, token };
            let paths = list_secret_paths_usecase(params).await?;
            for path in paths {
                println!("{path}");
            }
        }
        Command::Get { sync, path } => {
            if sync {
                let stop = sync_replica(directory.clone(), network, token.clone()).await?;

                if stop.is_cancelled() {
                    return Ok(STOPPED_BY_SIGNAL);
                }
            }

            let params = get_secret::RawParams {
                directory,
                token,
                path,
            };
            let value = get_secret_usecase(params).await?;
            write_stdout(&value)?;
        }
        Command::Run {
            prefix,
            shell_command,
        } => {
            let command = vec!["/bin/sh".into(), "-c".into(), shell_command.into()];
            let stop = shutdown_signal()?;
            let params = run_application::RawParams {
                directory,
                token,
                prefix,
                command,
                shutdown: stop.clone(),
            };
            let status = run_application_usecase(params).await?;
            let exit = child_status(&stop, status);
            return Ok(exit);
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
            let params = start_agent::RawParams {
                directory,
                network,
                token,
                interval,
                sync,
                prefix,
                command,
                shutdown: stop.clone(),
                report: report_agent_event,
            };
            let status = start_agent_usecase(params).await?;
            let exit = child_status(&stop, status);
            return Ok(exit);
        }
        Command::Sync => {
            sync_replica(directory, network, token).await?;
        }
    }

    Ok(0)
}

// support
async fn sync_replica(
    directory: PathBuf,
    network: NetworkConfig,
    token: Option<String>,
) -> UsecaseResult<CancellationToken> {
    let stop = shutdown_signal()?;
    let params = sync_vault::RawParams {
        confirm: None,
        directory,
        network,
        token,
        shutdown: stop.clone(),
        report: report_agent_event,
    };
    sync_vault_usecase(params).await?;

    Ok(stop)
}

fn write_stdout(bytes: &[u8]) -> anyhow::Result<()> {
    io::stdout().lock().write_all(bytes)?;
    Ok(())
}

fn child_status(stop: &CancellationToken, status: i32) -> i32 {
    let stopped_cleanly_by_signal = status == 0 && stop.is_cancelled();
    if stopped_cleanly_by_signal {
        return STOPPED_BY_SIGNAL;
    }
    status
}

fn print_member(member: &Member) {
    println!(
        "ID={}\nVAULTEMORT_TOKEN={}",
        identity::id(member),
        identity::token(member)
    );
}

fn print_pairs(pairs: Vec<(String, String)>) {
    for (prefix, id) in pairs {
        println!("{prefix} {id}");
    }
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
