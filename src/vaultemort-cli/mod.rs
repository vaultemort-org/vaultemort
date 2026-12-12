mod arguments;
#[path = "main.rs"]
mod cli;

use arguments::{Cli, Command, Mode, network_config, publish_operations_in_argument_order};
use clap::{CommandFactory, FromArgMatches};
use std::{
    env,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use vaultemort::{
    Member, UsecaseError, UsecaseResult, identity,
    usecases::{
        add_admin::{self, add_admin_usecase},
        add_member::{self, add_member_usecase},
        delete_secret::{self, delete_secret_usecase},
        generate_admin::{self, generate_admin_usecase},
        generate_member_id::{self, generate_member_id_usecase},
        get_secret::{self, get_secret_usecase},
        list_admins::{self, list_admins_usecase},
        list_members::{self, list_members_usecase},
        list_secret_paths::{self, list_secret_paths_usecase},
        publish_vault::{self, Operation, publish_vault_usecase},
        remove_admin::{self, remove_admin_usecase},
        remove_member::{self, remove_member_usecase},
        run_application::{self, run_application_usecase},
        start_agent::{self, AgentEvent, NetworkConfig, SyncMode, start_agent_usecase},
        sync_vault::{self, sync_vault_usecase},
    },
};

const FAILED: u8 = 1;
const INVALID_INPUT: u8 = 2;
const STOPPED_BY_SIGNAL: i32 = 143;

#[tokio::main]
async fn main() -> ExitCode {
    cli::run().await
}

#[cfg(test)]
mod tests {
    mod arguments;
}
