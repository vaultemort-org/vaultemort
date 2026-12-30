mod main;
mod validator;

use crate::{
    Member, Storage, SyncOptions,
    repositories::{
        member,
        mesh::{self, Schedule, synchronize},
        vault,
    },
};

#[cfg(not(target_arch = "wasm32"))]
use crate::{
    repositories::application::{Application, supervise},
    utils::vault as vault_utils,
};
use anyhow::Result;
use std::{ffi::OsString, time::Duration};

#[cfg(not(target_arch = "wasm32"))]
use tokio::join;
use tokio::sync::watch;
use validator::{Params, parse_params};

pub use crate::repositories::mesh::{AgentEvent, NetworkConfig};
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub use iroh::{EndpointAddr, EndpointId, RelayMode};
pub type UsecaseResult = crate::utils::error::UsecaseResult<i32>;
pub use main::start_agent_usecase;
pub use validator::{RawParams, SyncMode};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        SignedVault,
        repositories::vault::accept_publication,
        usecases::{
            list_secrets::{self, list_secrets_usecase},
            publish_vault::Operation,
            sync_vault::{self, sync_vault_usecase},
        },
        utils::{
            identity,
            mesh::{MeshEvent, TestPeer},
        },
    };
    use anyhow::Context;
    use iroh::EndpointAddr;
    use iroh_blobs::Hash;
    use serde_json::from_slice;
    use std::{fs, net::UdpSocket, path::Path, sync::Arc};
    use tempfile::tempdir;
    use tokio::{
        spawn,
        sync::mpsc,
        task::JoinHandle,
        time::{sleep, timeout},
    };
    use tokio_util::sync::CancellationToken;

    mod recovery;
    mod usecase;
    mod validator;

    // support
    fn agent_request<F: Fn(AgentEvent) + Sync + Send + 'static>(
        vault: &TestVault,
        shutdown: CancellationToken,
        report: F,
    ) -> RawParams {
        RawParams {
            storage: Storage::file(&vault.vault_file),
            token: vault.token.clone(),
            sync: SyncOptions {
                network: vault.network.clone(),
                shutdown,
                report: Arc::new(report),
            },
            mode: SyncMode::Live,
            interval: None,
            path: None,
            command: Vec::new(),
        }
    }
}
