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
use iroh::EndpointId;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use tokio_util::sync::CancellationToken;

pub(super) use main::supersedes;
pub(crate) use main::{
    accept_publication, check_topic, commit, id, open, open_or_create, read_changed, require_admin,
    require_version, status, version,
};

pub(crate) struct Vault {
    directory: PathBuf,
    pub(super) revision: Option<PathBuf>,
    previous: Option<SignedVault>,
    pub(super) member: Member,
    pub(super) content: VaultContent,
    pub(super) staged_secrets: BTreeMap<String, Vec<u8>>,
    pub(super) staged_labels: Option<BTreeMap<EndpointId, String>>,
}

pub(crate) struct SignedDraft {
    directory: PathBuf,
    member: Member,
    base: Option<PathBuf>,
    bytes: Vec<u8>,
    admins_version: u64,
    version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VaultVersion {
    pub admins_version: u64,
    pub version: u64,
}

pub struct Publication {
    pub hash: iroh_blobs::Hash,
    pub vault_id: String,
    pub admins_version: u64,
    pub version: u64,
}

impl Publication {
    pub fn vault_version(&self) -> VaultVersion {
        VaultVersion {
            admins_version: self.admins_version,
            version: self.version,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultStatus {
    pub vault_id: String,
    pub version: VaultVersion,
    pub secret_count: usize,
    pub admin_count: usize,
    pub is_admin: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("vault changed since this draft was opened")]
    StaleDraft,
    #[error("committed {version}; peer confirmation failed")]
    Unconfirmed {
        version: u64,
        #[source]
        source: anyhow::Error,
    },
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
    main::{publish, sign},
    std::fs,
};

#[cfg(test)]
mod test;
