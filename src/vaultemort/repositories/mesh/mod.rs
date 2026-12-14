mod agent;
mod broadcast;
mod sync;

use super::vault::{accept_publication, supersedes};
use crate::{
    Member, Storage,
    utils::{
        error::Rejection,
        identity,
        mesh::{self as net, Mesh},
        storage::{self, LeaseKind},
        vault as vault_utils,
    },
};
use anyhow::{Result, anyhow, bail, ensure};
use iroh::{EndpointAddr, EndpointId};
use iroh_blobs::Hash;
use iroh_docs::engine::LiveEvent;
use n0_future::StreamExt;
use std::{collections::HashSet, sync::Arc, time::Duration};
use sync::{check_selected, publish_newer_local_vault};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time,
};
use tokio_util::sync::CancellationToken;

pub use crate::utils::mesh::NetworkConfig;
pub(crate) use agent::{
    open_agent, refresh, should_refresh, sync_if_empty, sync_once, synchronize,
};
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

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("synchronization cancelled")]
    Cancelled,
    #[error("in-memory storage cannot initialize a vault; synchronize with an existing peer first")]
    MissingPeer,
}

#[derive(Clone, Copy)]
pub(crate) enum Schedule {
    Live,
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
    _lease: storage::Lease,
}

#[derive(Default)]
struct PublicationTracker {
    checked: Option<(Hash, Option<Hash>, bool)>,
    downloading: Option<Hash>,
    recovery: JoinSet<Result<()>>,
}

#[cfg(test)]
use {
    crate::{MeshTopic, usecases::publish_vault::Operation},
    iroh::{RelayMode, SecretKey},
    std::fs,
};

#[cfg(test)]
mod test;
