mod arguments;
use arguments::{Cli, Command, Mode, ordered_operations};
use clap::{CommandFactory, FromArgMatches};
use std::{
    env,
    fmt::Display,
    io::{self, Write},
    process::ExitCode,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use vaultemort::{
    Member, UsecaseError, identity,
    usecases::{
        add_admin::{self, add_admin_usecase},
        add_member::{self, add_member_usecase},
        delete_secret::{self, delete_secret_usecase},
        generate_admin_id::{self, generate_admin_id_usecase},
        generate_member_id::{self, generate_member_id_usecase},
        get_secret::{self, get_secret_usecase},
        list_admins::{self, list_admins_usecase},
        list_members::{self, list_members_usecase},
        publish_vault::{self, Operation, publish_vault_usecase},
        remove_admin::{self, remove_admin_usecase},
        remove_member::{self, remove_member_usecase},
        run_application::{self, run_application_usecase},
        start_agent::{self, AgentEvent, SyncMode, start_agent_usecase},
        sync_vault::{self, sync_vault_usecase},
    },
};

const FAILED: u8 = 1;
const INVALID_INPUT: i32 = 2;
const STOPPED_BY_SIGNAL: i32 = 143;

#[tokio::main]
async fn main() -> ExitCode {
    let mut matches = Cli::command().get_matches();
    let operations = matches
        .subcommand_matches("publish")
        .map(ordered_operations)
        .unwrap_or_default();
    let cli = Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.exit());

    match dispatch(cli, operations).await {
        Ok(status) => ExitCode::from(status as u8),
        Err(error) => {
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

macro_rules! command_value {
    ($outcome:expr) => {
        match $outcome {
            Ok(value) => value,
            Err(UsecaseError::InvalidParams(error)) => return invalid_input(error),
            Err(UsecaseError::Failure(error)) => return Err(error),
        }
    };
}

async fn dispatch(cli: Cli, operations: Vec<Operation>) -> anyhow::Result<i32> {
    let directory = cli.dir;
    let network = cli.network.into();
    let token = env::var("VAULTEMORT_TOKEN").ok();

    match cli.command {
        Command::GenerateAdminId => {
            let params = generate_admin_id::RawParams { token };
            let admin = command_value!(generate_admin_id_usecase(params));
            print_member(&admin);
        }
        Command::GenerateMemberId { add_to } => {
            let params = generate_member_id::RawParams {
                directory,
                network,
                token,
                add_to,
            };
            let member = command_value!(generate_member_id_usecase(params).await);
            print_member(&member);
        }
        Command::Admins => {
            let params = list_admins::RawParams { directory, token };
            let admins = command_value!(list_admins_usecase(params).await);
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
            let publication = command_value!(add_admin_usecase(params).await);
            println!("published {}", publication.version);
        }
        Command::RemoveAdmin { id } => {
            let params = remove_admin::RawParams {
                directory,
                token,
                network,
                id,
            };
            let publication = command_value!(remove_admin_usecase(params).await);
            println!("published {}", publication.version);
        }
        Command::Members => {
            let params = list_members::RawParams { directory, token };
            let members = command_value!(list_members_usecase(params).await);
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
            let publication = command_value!(add_member_usecase(params).await);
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
            let publication = command_value!(remove_member_usecase(params).await);
            println!("published {}", publication.version);
        }
        Command::Publish(_) => {
            let params = publish_vault::RawParams {
                directory,
                token,
                network,
                operations,
            };
            let publication = command_value!(publish_vault_usecase(params).await);
            println!("published {}", publication.version);
        }
        Command::Delete { path } => {
            let params = delete_secret::RawParams {
                directory,
                token,
                network,
                path,
            };
            let publication = command_value!(delete_secret_usecase(params).await);
            println!("published {}", publication.version);
        }
        Command::Get { path } => {
            let params = get_secret::RawParams {
                directory,
                token,
                path,
            };
            let value = command_value!(get_secret_usecase(params).await);
            io::stdout().lock().write_all(&value)?;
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
            let status = command_value!(run_application_usecase(params).await);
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
            let status = command_value!(start_agent_usecase(params).await);
            return Ok(child_status(&stop, status));
        }
        Command::Sync => {
            let stop = shutdown_signal()?;
            let params = sync_vault::RawParams {
                directory,
                network,
                token,
                shutdown: stop,
                report: report_agent_event,
            };
            command_value!(sync_vault_usecase(params).await);
        }
    }

    Ok(0)
}

fn invalid_input(error: impl Display) -> anyhow::Result<i32> {
    eprintln!("vaultemort: {error}");
    Ok(INVALID_INPUT)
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
        AgentEvent::Listening(address) => eprintln!("listening: {}", address.id),
        AgentEvent::Verified => eprintln!("peer synchronization verified"),
        AgentEvent::Retry(reason) => eprintln!("synchronization: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    mod arguments;
}
