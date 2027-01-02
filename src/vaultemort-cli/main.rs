use super::*;

pub(super) async fn run(stop: &CancellationToken) -> UsecaseResult<i32> {
    let (cli, operations) = arguments::parse();

    let Some(command) = cli.command else {
        Cli::command()
            .print_long_help()
            .map_err(anyhow::Error::from)?;
        return Ok(0);
    };

    let storage = cli.storage;
    let network = network_config(cli.network);
    let token = env::var("VAULTEMORT_TOKEN").ok();

    let local_read = matches!(storage, Storage::File(_))
        && matches!(
            command,
            Command::Admins
                | Command::Members
                | Command::Secrets
                | Command::Get { refresh: false, .. }
        );
    if !local_read {
        cancel_on_signal(stop)?;
    }

    let sync = SyncOptions {
        network,
        shutdown: stop.clone(),
        report: Arc::new(report_agent_event),
    };

    match command {
        Command::GenerateAdmin => {
            let admin = generate_admin_usecase(GenerateAdmin {
                token,
                network: sync.network,
            })?;

            println!(
                "ID={}\nVAULTEMORT_TOKEN={}",
                identity::id(&admin),
                identity::token(&admin)
            );
        }

        Command::GenerateMemberId { add_to } => {
            let member = generate_member_id_usecase(GenerateMemberId {
                storage,
                sync,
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
            let admins = list_admins_usecase(ListAdmins {
                storage,
                token,
                sync,
            })
            .await?;

            for id in admins {
                println!("{id}");
            }
        }

        Command::Members => {
            let members = list_members_usecase(ListMembers {
                storage,
                token,
                sync,
            })
            .await?;

            for (path, id) in members {
                println!("{path} {id}");
            }
        }

        Command::Secrets => {
            let paths = list_secret_paths_usecase(ListSecretPaths {
                storage,
                token,
                sync,
            })
            .await?;

            for path in paths {
                println!("{path}");
            }
        }

        Command::Get { refresh, path } => {
            let value = get_secret_usecase(GetSecret {
                storage,
                sync,
                token,
                refresh,
                path,
            })
            .await?;

            io::stdout()
                .lock()
                .write_all(&value)
                .map_err(anyhow::Error::from)?;
        }

        Command::Run {
            mode,
            interval,
            path,
            command,
        } => {
            let status = match mode {
                RunMode::Local => {
                    if matches!(storage, Storage::Memory(_)) {
                        return Err(UsecaseError::InvalidParams(ParamError::LocalMemoryStorage));
                    }

                    if interval.is_some() {
                        return Err(UsecaseError::InvalidParams(ParamError::UnexpectedInterval));
                    }

                    run_application_usecase(RunApplication {
                        storage,
                        sync,
                        token,
                        path,
                        command,
                    })
                    .await?
                }
                RunMode::Live => {
                    start_agent_usecase(StartAgent {
                        storage,
                        sync,
                        token,
                        interval,
                        mode: SyncMode::Live,
                        path: Some(path),
                        command,
                    })
                    .await?
                }
                RunMode::Interval => {
                    start_agent_usecase(StartAgent {
                        storage,
                        sync,
                        token,
                        interval,
                        mode: SyncMode::Interval,
                        path: Some(path),
                        command,
                    })
                    .await?
                }
            };

            return Ok(status);
        }

        Command::Agent { mode, interval } => {
            let status = start_agent_usecase(StartAgent {
                storage,
                sync,
                token,
                interval,
                mode: mode.into(),
                path: None,
                command: Vec::new(),
            })
            .await?;

            return Ok(status);
        }

        Command::Sync => {
            sync_vault_usecase(SyncVault {
                confirm: None,
                storage,
                sync,
                token,
            })
            .await?;
        }

        Command::AddAdmin { id } => {
            let publication = add_admin_usecase(AddAdmin {
                storage,
                sync,
                token,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::RemoveAdmin { id } => {
            let publication = remove_admin_usecase(RemoveAdmin {
                storage,
                sync,
                token,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::AddMember { path, id } => {
            let publication = add_member_usecase(AddMember {
                storage,
                sync,
                token,
                path,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::RemoveMember { path, id } => {
            let publication = remove_member_usecase(RemoveMember {
                storage,
                sync,
                token,
                path,
                id,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::Delete { path } => {
            let publication = delete_secret_usecase(DeleteSecret {
                storage,
                sync,
                token,
                path,
            })
            .await?;

            println!("published {}", publication.version);
        }

        Command::Publish(options) => {
            let publication = publish_vault_usecase(PublishVault {
                confirm: !options.no_confirm,
                storage,
                sync,
                token,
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
    let code = match result {
        Ok(0) => 0,
        Ok(status) => return ExitCode::from(status as u8),
        Err(UsecaseError::InvalidParams(error)) => {
            eprintln!("vaultemort: {error}");
            INVALID_INPUT
        }
        Err(UsecaseError::Failure(error)) => {
            if !matches!(error.downcast_ref(), Some(SyncError::Cancelled)) {
                print_failure(&error);
            }

            FAILED
        }
    };

    if stop.is_cancelled() {
        return ExitCode::from(STOPPED_BY_SIGNAL);
    }

    ExitCode::from(code)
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
