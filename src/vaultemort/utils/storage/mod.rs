#[cfg(not(target_arch = "wasm32"))]
mod file;

use crate::utils::error::StorageError;
use anyhow::{Result, ensure};
use iroh_blobs::Hash;
use n0_future::time::{Instant, sleep};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::sync::{Mutex, OwnedMutexGuard};

#[cfg(not(target_arch = "wasm32"))]
use anyhow::anyhow;
#[cfg(not(target_arch = "wasm32"))]
use nix::libc;
#[cfg(any(target_os = "linux", target_os = "android"))]
use nix::{
    errno::Errno,
    fcntl::{FcntlArg, fcntl},
};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
};
#[cfg(not(target_arch = "wasm32"))]
use tempfile::NamedTempFile;
#[cfg(not(target_arch = "wasm32"))]
use url::Url;

const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// Clones share a replica. Each call to `Storage::memory()` starts empty.
#[derive(Clone)]
pub enum Storage {
    #[cfg(not(target_arch = "wasm32"))]
    File(PathBuf),
    Memory(MemoryStorage),
}

impl Storage {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_uri(uri: &str) -> Result<Self> {
        if uri == "memory://" {
            return Ok(Self::memory());
        }

        let path = file::parse_path(uri)?;
        Ok(Self::file(path))
    }

    #[cfg(not(target_arch = "wasm32"))]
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

/// The stored vault bytes as read, and the revision a later write must still match.
pub(crate) struct Snapshot {
    pub bytes: Option<Vec<u8>>,
    pub revision: Option<Hash>,
}

#[derive(Clone, Copy)]
pub(crate) enum Role {
    Agent,
    Broadcast,
}

/// Held for as long as the role is active.
pub(crate) struct Claim {
    _lease: Lease,
}

pub(crate) async fn read(storage: &Storage) -> Result<Snapshot> {
    let bytes = with_lock(storage, |replica| {
        let bytes = match replica {
            #[cfg(not(target_arch = "wasm32"))]
            Replica::File(file) => file.bytes.take(),
            Replica::Memory(state) => state.bytes.clone(),
        };
        Ok(bytes)
    })
    .await?;

    let revision = bytes.as_deref().map(Hash::new);
    Ok(Snapshot { bytes, revision })
}

pub(crate) async fn revision(storage: &Storage) -> Result<Option<Hash>> {
    let revision = with_lock(storage, |replica| Ok(current_revision(replica))).await?;
    Ok(revision)
}

pub(crate) async fn write(storage: &Storage, snapshot: &Snapshot, bytes: Vec<u8>) -> Result<()> {
    let expected = snapshot.revision;

    with_lock(storage, move |replica| {
        ensure!(current_revision(replica) == expected, StorageError::Stale);

        activate(replica, bytes)?;
        Ok(())
    })
    .await?;

    Ok(())
}

// A starting agent waits for an active broadcast and excludes new ones.
pub(crate) async fn claim(storage: &Storage, role: Role) -> Result<Option<Claim>> {
    let lease = with_lock(storage, move |replica| match role {
        Role::Agent => try_lease(replica, Role::Agent),
        Role::Broadcast => {
            if try_lease(replica, Role::Agent)?.is_none() {
                return Ok(None);
            }

            try_lease(replica, Role::Broadcast)
        }
    })
    .await?;

    let Some(lease) = lease else {
        return Ok(None);
    };

    if matches!(role, Role::Agent) {
        wait_for_broadcast(storage).await?;
    }

    Ok(Some(Claim { _lease: lease }))
}

pub(crate) fn requires_confirmation(storage: &Storage) -> bool {
    matches!(storage, Storage::Memory(_))
}

pub(crate) async fn has_state(storage: &Storage) -> Result<bool> {
    match storage {
        #[cfg(not(target_arch = "wasm32"))]
        Storage::File(path) => file::has_state(path),
        Storage::Memory(memory) => {
            let exists = memory.state.lock().await.bytes.is_some();
            Ok(exists)
        }
    }
}

// support
#[derive(Default)]
struct MemoryState {
    bytes: Option<Vec<u8>>,
    agent: Weak<()>,
    broadcast: Weak<()>,
}

enum Replica {
    #[cfg(not(target_arch = "wasm32"))]
    File(FileReplica),
    Memory(OwnedMutexGuard<MemoryState>),
}

#[cfg(not(target_arch = "wasm32"))]
struct FileReplica {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
    _lock: File,
}

enum Lease {
    #[cfg(not(target_arch = "wasm32"))]
    File {
        _lock: File,
    },
    Memory {
        _lock: Arc<()>,
    },
}

async fn with_lock<T: Send + 'static>(
    storage: &Storage,
    action: impl FnOnce(&mut Replica) -> Result<T> + Send + 'static,
) -> Result<T> {
    match storage {
        #[cfg(not(target_arch = "wasm32"))]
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
            let mut state = Replica::Memory(memory.state.clone().lock_owned().await);

            let result = action(&mut state)?;
            Ok(result)
        }
    }
}

fn try_lease(replica: &mut Replica, role: Role) -> Result<Option<Lease>> {
    match replica {
        #[cfg(not(target_arch = "wasm32"))]
        Replica::File(file) => file::try_lease(&file.path, role),
        Replica::Memory(state) => {
            let slot = match role {
                Role::Agent => &mut state.agent,
                Role::Broadcast => &mut state.broadcast,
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

async fn wait_for_broadcast(storage: &Storage) -> Result<()> {
    let started = Instant::now();

    loop {
        let available = with_lock(storage, |replica| {
            let lease = try_lease(replica, Role::Broadcast)?;
            Ok(lease.is_some())
        })
        .await?;

        if available {
            return Ok(());
        }

        ensure!(
            started.elapsed() < LOCK_TIMEOUT,
            StorageError::BroadcastRunning
        );
        sleep(Duration::from_millis(50)).await;
    }
}

fn activate(replica: &mut Replica, bytes: Vec<u8>) -> Result<()> {
    match replica {
        #[cfg(not(target_arch = "wasm32"))]
        Replica::File(file) => file::replace(&file.path, &bytes)?,
        Replica::Memory(state) => state.bytes = Some(bytes),
    }

    Ok(())
}

fn current_revision(replica: &Replica) -> Option<Hash> {
    let bytes = match replica {
        #[cfg(not(target_arch = "wasm32"))]
        Replica::File(file) => file.bytes.as_deref(),
        Replica::Memory(state) => state.bytes.as_deref(),
    };
    bytes.map(Hash::new)
}
