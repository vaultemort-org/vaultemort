use super::*;

pub(super) async fn run(stop: &CancellationToken) -> UsecaseResult<i32> {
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

    match command {
        Command::GenerateAdmin => {
            let admin = generate_admin_usecase(GenerateAdmin { token, network })?;

            println!(
                "ID={}\nVAULTEMORT_TOKEN={}",
                identity::id(&admin),
                identity::token(&admin)
            );
        }

        Command::GenerateMemberId { add_to } => {
            let member = generate_member_id_usecase(GenerateMemberId {
                directory,
                network,
                token,
                add_to,
            })
            .await?;

            println!(
                "ID={}\nVAULTEMORT_TOKEN={}",
                identity::id(&member),
                identity::token(&member)
            );
        }

        Command::Admins => {
            let admins = list_admins_usecase(ListAdmins { directory, token }).await?;

            for id in admins {
                println!("{id}");
            }
        }

        Command::Members => {
            let members = list_members_usecase(ListMembers { directory, token }).await?;

            for (prefix, id) in members {
                println!("{prefix} {id}");
            }
        }

        Command::Secrets => {
            let paths = list_secret_paths_usecase(ListSecretPaths { directory, token }).await?;

            for path in paths {
                println!("{path}");
            }
        }

        Command::Get { sync, path } => {
            if sync {
                cancel_on_signal(stop)?;
            }

            let value = get_secret_usecase(GetSecret {
                directory,
                network,
                token,
                sync,
                shutdown: stop.clone(),
                report: report_agent_event,
                path,
            })
            .await?;

            io::stdout()
                .lock()
                .write_all(&value)
                .map_err(anyhow::Error::from)?;
        }

        Command::Run {
            prefix,
            shell_command,
        } => {
            cancel_on_signal(stop)?;

            let status = run_application_usecase(RunApplication {
                directory,
                token,
                prefix,
                command: vec!["/bin/sh".into(), "-c".into(), shell_command.into()],
                shutdown: stop.clone(),
            })
            .await?;

            return Ok(status);
        }

        Command::Agent {
            sync,
            interval,
            prefix,
            command,
        } => {
            cancel_on_signal(stop)?;

            let status = start_agent_usecase(StartAgent {
                directory,
                network,
                token,
                interval,
                sync: sync.into(),
                prefix,
                command,
                shutdown: stop.clone(),
                report: report_agent_event,
            })
            .await?;

            return Ok(status);
        }

        Command::Sync => {
            cancel_on_signal(stop)?;

            sync_vault_usecase(SyncVault {
                confirm: None,
                directory,
                network,
                token,
                shutdown: stop.clone(),
                report: report_agent_event,
            })
            .await?;
        }

        Command::AddAdmin { id } => {
            let publication = add_admin_usecase(AddAdmin {
                directory,
                token,
                network,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::RemoveAdmin { id } => {
            let publication = remove_admin_usecase(RemoveAdmin {
                directory,
                token,
                network,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::AddMember { prefix, id } => {
            let publication = add_member_usecase(AddMember {
                directory,
                token,
                network,
                prefix,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::RemoveMember { prefix, id } => {
            let publication = remove_member_usecase(RemoveMember {
                directory,
                token,
                network,
                prefix,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::Delete { path } => {
            let publication = delete_secret_usecase(DeleteSecret {
                directory,
                token,
                network,
                path,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::Publish(options) => {
            let publication = publish_vault_usecase(PublishVault {
                confirm: !options.no_confirm,
                report: report_agent_event,
                directory,
                token,
                network,
                operations,
                expected_version: None,
            })
            .await?;

            println!("published {}", publication.version);
        }
    }

    Ok(0)
}

pub(super) fn exit_code(stop: &CancellationToken, result: UsecaseResult<i32>) -> ExitCode {
    if stop.is_cancelled() {
        return ExitCode::from(STOPPED_BY_SIGNAL);
    }

    match result {
        Ok(status) => ExitCode::from(status as u8),
        Err(UsecaseError::InvalidParams(error)) => {
            eprintln!("vaultemort: {error}");
            ExitCode::from(INVALID_INPUT)
        }
        Err(UsecaseError::Failure(error)) => {
            print_failure(&error);
            ExitCode::from(FAILED)
        }
    }
}

// support
fn cancel_on_signal(stop: &CancellationToken) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;

    let stop = stop.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => (),
            _ = interrupt.recv() => (),
            _ = hangup.recv() => (),
        }
        stop.cancel();
    });

    Ok(())
}

fn print_failure(error: &anyhow::Error) {
    let Some(committed) = error.downcast_ref::<RegistrationFailure>() else {
        eprintln!("vaultemort: {error:#}");
        return;
    };

    println!(
        "ID={}\nVAULTEMORT_TOKEN={}",
        identity::id(&committed.member),
        identity::token(&committed.member)
    );
    eprintln!("vaultemort: {:#}", committed.error);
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
