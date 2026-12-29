mod main;

use super::mesh;
use crate::{
    Member, MeshTopic, SignedVault, Storage, SyncOptions, VaultContent,
    utils::{
        error::{Rejection, StorageError},
        identity,
        storage::{self, Snapshot},
        vault as vault_utils,
    },
};
use anyhow::{Context, Result, ensure};
use iroh_blobs::Hash;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use main::read_changed;
pub(super) use main::supersedes;
pub(crate) use main::{
    accept_publication, check_topic, commit, commit_confirmed, id, open, open_for_update,
    open_or_create, open_synced, raw_json, read_accepted, require_admin, require_version, status,
    version,
};

pub(crate) struct Vault {
    storage: Storage,
    pub(super) snapshot: Snapshot,
    previous: Option<SignedVault>,
    pub(super) member: Member,
    pub(super) content: VaultContent,
    pub(super) staged_secrets: BTreeMap<String, Vec<u8>>,
    pub(super) staged_metadata: Option<BTreeMap<String, String>>,
}

pub(crate) struct SignedDraft {
    storage: Storage,
    member: Member,
    base: Snapshot,
    bytes: Vec<u8>,
    admins_version: u64,
    version: u64,
}

pub(crate) struct AcceptedVault {
    pub vault: SignedVault,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Acceptance {
    Accepted(VaultVersion),
    Stale,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VaultVersion {
    pub admins_version: u64,
    pub version: u64,
}

pub struct Publication {
    pub hash: Hash,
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
mod tests {
    use super::*;
    use crate::repositories::{admin, member, secret};
    use crate::test_support::{enroll, new_signer, publish as publish_ops, read, root};
    use crate::usecases::{publish_vault::Operation, remove_admin};
    use crate::utils::encryption;
    use iroh::EndpointId;
    use main::{publish, sign};
    use std::collections::BTreeSet;
    use std::fs;

    mod accept_publication;
    mod publish;
    mod sign;
}
