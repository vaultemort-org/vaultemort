mod file;

use crate::{
    Member, MeshTopic, SignedVault,
    utils::{identity, vault},
};
use anyhow::{Context, Result, anyhow, ensure};
use iroh_blobs::Hash;
use nix::libc;
#[cfg(any(target_os = "linux", target_os = "android"))]
use nix::{
    errno::Errno,
    fcntl::{FcntlArg, fcntl},
};
use serde::Deserialize;
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, OwnedMutexGuard};
use url::Url;

// Transactions hold the lock for milliseconds; a longer wait means a stuck process.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// Clones share a replica. Each call to `Storage::memory()` starts empty.
#[derive(Clone)]
pub enum Storage {
    File(PathBuf),
    Memory(MemoryStorage),
}

impl Storage {
    pub fn from_uri(uri: &str) -> Result<Self> {
        if uri == "memory://" {
            return Ok(Self::memory());
        }

        let path = file::parse_path(uri)?;
        Ok(Self::file(path))
    }

    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    pub fn memory() -> Self {
        Self::Memory(MemoryStorage::default())
    }
}

#[derive(Clone, Default)]
pub struct MemoryStorage {
    state: Arc<Mutex<MemoryState>>,
}

#[derive(Default)]
pub(crate) struct MemoryState {
    bytes: Option<Vec<u8>>,
    agent: Weak<()>,
    broadcast: Weak<()>,
}

pub(crate) enum Replica {
    File(FileReplica),
    Memory(OwnedMutexGuard<MemoryState>),
}

#[derive(Clone, Copy)]
pub(crate) enum LeaseKind {
    Agent,
    Broadcast,
}

pub(crate) enum Lease {
    File { _lock: File },
    Memory { _lock: Arc<()> },
}

pub(crate) struct FileReplica {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
    _lock: File,
}

pub(crate) struct AcceptedVault {
    pub vault: SignedVault,
    pub bytes: Vec<u8>,
}

pub(crate) async fn with_lock<T: Send + 'static>(
    storage: &Storage,
    action: impl FnOnce(&mut Replica) -> Result<T> + Send + 'static,
) -> Result<T> {
    match storage {
        Storage::File(path) => {
            let path = path.clone();
            let result = tokio::task::spawn_blocking(move || {
                let file = file::lock(&path)?;
                action(&mut Replica::File(file))
            })
            .await??;

            Ok(result)
        }
        Storage::Memory(memory) => {
            let state = memory.state.clone().lock_owned().await;
            action(&mut Replica::Memory(state))
        }
    }
}

pub(crate) fn requires_confirmation(storage: &Storage) -> bool {
    matches!(storage, Storage::Memory(_))
}

pub(crate) async fn has_state(storage: &Storage) -> Result<bool> {
    match storage {
        Storage::File(path) => Ok(path.try_exists()?),
        Storage::Memory(memory) => Ok(memory.state.lock().await.bytes.is_some()),
    }
}

pub(crate) fn try_lease(replica: &mut Replica, kind: LeaseKind) -> Result<Option<Lease>> {
    match replica {
        Replica::File(file) => file::try_lease(&file.path, kind),
        Replica::Memory(state) => {
            let slot = match kind {
                LeaseKind::Agent => &mut state.agent,
                LeaseKind::Broadcast => &mut state.broadcast,
            };
            if slot.upgrade().is_some() {
                return Ok(None);
            }

            let lock = Arc::new(());
            *slot = Arc::downgrade(&lock);
            Ok(Some(Lease::Memory { _lock: lock }))
        }
    }
}

pub(crate) fn matches_topic(replica: &Replica, topic: &MeshTopic) -> Result<bool> {
    #[derive(Deserialize)]
    struct Header {
        vault_id: String,
    }

    let Some(bytes) = accepted_bytes(replica) else {
        return Ok(true);
    };

    let header: Header = serde_json::from_slice(bytes)?;
    Ok(header.vault_id == identity::topic_vault_id(topic))
}

pub(crate) fn accepted(replica: &Replica, member: &Member) -> Result<Option<AcceptedVault>> {
    let Some(bytes) = accepted_bytes(replica) else {
        return Ok(None);
    };

    let vault = vault::verify(bytes, &identity::vault_id(member), member.root)
        .context("invalid accepted vault")?;
    let bytes = bytes.to_vec();
    Ok(Some(AcceptedVault { vault, bytes }))
}

pub(crate) fn activate(replica: &mut Replica, bytes: Vec<u8>) -> Result<()> {
    match replica {
        Replica::File(file) => {
            file::replace(&file.path, &bytes)?;
            file.bytes = Some(bytes);
        }
        Replica::Memory(state) => state.bytes = Some(bytes),
    }

    Ok(())
}

pub(crate) async fn revision(storage: &Storage) -> Result<Option<Hash>> {
    let revision = with_lock(storage, |replica| Ok(active_revision(replica))).await?;
    Ok(revision)
}

pub(crate) fn active_revision(replica: &Replica) -> Option<Hash> {
    accepted_bytes(replica).map(Hash::new)
}

// support
fn accepted_bytes(replica: &Replica) -> Option<&[u8]> {
    match replica {
        Replica::File(file) => file.bytes.as_deref(),
        Replica::Memory(state) => state.bytes.as_deref(),
    }
}
