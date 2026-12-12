mod arguments;
#[path = "main.rs"]
mod cli;

use arguments::{Cli, Command, Mode, network_config};
use clap::{
    ArgAction, ArgMatches, Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum,
};
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    io::{self, Write},
    net::SocketAddr,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use vaultemort::{
    DEFAULT_PROBE_PORT, Member, NetworkConfig, PeerTarget, UsecaseError, UsecaseResult, identity,
    parse_peer, resolve_peers,
    usecases::{
        add_admin::{RawParams as AddAdmin, add_admin_usecase},
        add_member::{RawParams as AddMember, add_member_usecase},
        delete_secret::{RawParams as DeleteSecret, delete_secret_usecase},
        generate_admin::{RawParams as GenerateAdmin, generate_admin_usecase},
        generate_member_id::{
            RawParams as GenerateMemberId, RegistrationFailure, generate_member_id_usecase,
        },
        get_secret::{RawParams as GetSecret, get_secret_usecase},
        list_admins::{RawParams as ListAdmins, list_admins_usecase},
        list_members::{RawParams as ListMembers, list_members_usecase},
        list_secret_paths::{RawParams as ListSecretPaths, list_secret_paths_usecase},
        publish_vault::{Operation, RawParams as PublishVault, publish_vault_usecase},
        remove_admin::{RawParams as RemoveAdmin, remove_admin_usecase},
        remove_member::{RawParams as RemoveMember, remove_member_usecase},
        run_application::{RawParams as RunApplication, run_application_usecase},
        start_agent::{
            AgentEvent, RawParams as StartAgent, RelayMode, SyncMode, start_agent_usecase,
        },
        sync_vault::{RawParams as SyncVault, sync_vault_usecase},
    },
};

const FAILED: u8 = 1;
const INVALID_INPUT: u8 = 2;
const STOPPED_BY_SIGNAL: i32 = 143;

#[tokio::main]
async fn main() -> ExitCode {
    match cli::run().await {
        Ok(status) => ExitCode::from(status as u8),

        Err(UsecaseError::InvalidParams(error)) => {
            eprintln!("vaultemort: {error}");
            ExitCode::from(INVALID_INPUT)
        }

        Err(UsecaseError::Failure(error)) => {
            if let Some(registration) = error.downcast_ref::<RegistrationFailure>() {
                cli::print_member(&registration.member);
                eprintln!("vaultemort: {:#}", registration.error);
            } else {
                eprintln!("vaultemort: {error:#}");
            }

            ExitCode::from(FAILED)
        }
    }
}

#[cfg(test)]
mod tests {
    mod arguments;
}
