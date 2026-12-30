#[cfg(not(target_arch = "wasm32"))]
mod file;
mod main;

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

#[cfg(not(target_arch = "wasm32"))]
use main::LOCK_TIMEOUT;

pub(crate) use main::{claim, has_state, read, requires_confirmation, revision, write};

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
