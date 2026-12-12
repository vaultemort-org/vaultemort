mod agent;
mod broadcast;
mod sync;

use super::vault::{accept_publication, supersedes};
use crate::{
    Member,
    utils::{
        error::Rejection,
        identity,
        mesh::{self as net, Mesh},
        storage::{self, BroadcastReceipt},
        vault as vault_utils,
    },
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::{EndpointAddr, EndpointId};
use iroh_blobs::Hash;
use iroh_docs::engine::LiveEvent;
use n0_future::StreamExt;
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time,
};
use tokio_util::sync::CancellationToken;

pub use crate::utils::mesh::NetworkConfig;
pub(crate) use agent::{open_agent, sync_once, synchronize};
pub(super) use broadcast::broadcast;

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
    schedule: Schedule,
    network: NetworkConfig,
    directory: PathBuf,
    _lease: File,
}

enum Delivery {
    Announced,
    InSession,
    Open(File, PathBuf),
}

#[derive(Default)]
struct PublicationTracker {
    checked: Option<(Hash, Option<PathBuf>, bool)>,
    downloading: Option<Hash>,
    recovery: JoinSet<Result<()>>,
}

#[cfg(test)]
use {
    crate::{MeshTopic, usecases::publish_vault::Operation},
    iroh::{RelayMode, SecretKey},
    std::fs,
    sync::{check_selected, publish_newer_local_vault},
};

#[cfg(test)]
mod test;
