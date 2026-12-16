mod agent;
mod broadcast;
mod sync;

use super::vault::{Acceptance, accept_publication, read_accepted, supersedes};
use crate::{
    Member, Storage,
    utils::{
        error::Rejection,
        identity,
        mesh::{self as net, Mesh, MeshEvent, Selection},
        storage::{self, Role},
        vault as vault_utils,
    },
};
use anyhow::{Result, anyhow, bail, ensure};
use iroh::{EndpointAddr, EndpointId};
use iroh_blobs::Hash;
use n0_future::{StreamExt, task::JoinSet, time};
use std::{collections::HashSet, sync::Arc, time::Duration};
use sync::{check_selected, publish_newer_local_vault};
#[cfg(not(target_arch = "wasm32"))]
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub use crate::utils::{error::SyncError, mesh::NetworkConfig};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use agent::synchronize;
pub(crate) use agent::{check_sync_timeout, open_agent, refresh, sync_if_empty, sync_once};
pub(super) use broadcast::broadcast;

#[derive(Clone)]
pub struct SyncOptions {
    pub network: NetworkConfig,
    pub shutdown: CancellationToken,
    pub report: Arc<dyn Fn(AgentEvent) + Send + Sync>,
}

impl SyncOptions {
    pub fn new(network: NetworkConfig) -> Self {
        Self {
            network,
            shutdown: CancellationToken::new(),
            report: Arc::new(|_| {}),
        }
    }
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self::new(NetworkConfig::default())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Schedule {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Live,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Interval(Option<Duration>),
    Once,
    Confirm(Hash),
}

#[derive(Debug)]
pub enum AgentEvent {
    Listening {
        address: EndpointAddr,
        vault_id: String,
    },
    Synced(EndpointId),
    Verified,
    Retry(String),
}

pub(crate) type Reporter<'a> = &'a (dyn Fn(AgentEvent) + Sync);

pub(crate) struct Agent {
    member: Member,
    needs_initial_sync: bool,
    schedule: Schedule,
    network: NetworkConfig,
    _claim: storage::Claim,
}

#[derive(Default)]
struct PublicationTracker {
    checked: Option<(Hash, Option<Hash>, bool)>,
    downloading: Option<Hash>,
    recovery: JoinSet<Result<()>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TestVault, enroll, new_signer, publish, root};
    use crate::{MeshTopic, usecases::publish_vault::Operation};
    use iroh::{RelayMode, SecretKey};
    use std::fs;

    mod broadcast;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod open_agent;
    mod publish_newer_local_vault;
    mod sync_once;
}
