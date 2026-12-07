mod main;

use super::mesh;
use crate::{
    Member, NetworkConfig, SignedVault, VaultContent,
    utils::{
        error::Rejection,
        identity,
        storage::{self, Replica, SnapshotOrigin},
        vault as vault_utils,
    },
};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) use main::supersedes;
pub(crate) use main::{
    accept_publication, check_topic, commit, open, open_or_create, read_changed, require_admin,
};

pub(crate) struct Vault {
    directory: PathBuf,
    pub(super) revision: Option<PathBuf>,
    previous: Option<SignedVault>,
    pub(super) member: Member,
    pub(super) content: VaultContent,
    pub(super) staged_secrets: BTreeMap<String, Vec<u8>>,
}

pub(crate) struct SignedDraft {
    directory: PathBuf,
    member: Member,
    base: Option<PathBuf>,
    bytes: Vec<u8>,
    version: u64,
}

pub struct Publication {
    pub vault_id: String,
    pub version: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("vault changed since this draft was opened")]
    StaleDraft,
    #[error("committed {version}; broadcast failed")]
    Broadcast {
        version: u64,
        #[source]
        source: anyhow::Error,
    },
}

#[cfg(test)]
use {
    super::{admin, member, secret},
    crate::usecases::{publish_vault::Operation, remove_admin},
    iroh::EndpointId,
    main::{publish, sign},
    std::fs,
};

#[cfg(test)]
mod test;
