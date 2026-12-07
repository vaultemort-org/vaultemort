use crate::{
    Member, MeshTopic, SignedVault,
    utils::{identity, vault},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};

const PUBLICATION_BASE: &str = "publication-base";
const VAULT_ID_FILE: &str = "vault-id";

pub(crate) struct Replica {
    directory: PathBuf,
    private: PathBuf,
    _lock: File,
}

// A waiting command keeps its own receipt even if a later commit replaces the active file.
pub(crate) struct BroadcastReceipt {
    pub revision: String,
    file: File,
}

pub(crate) struct Snapshot {
    pub vault: SignedVault,
    pub bytes: Vec<u8>,
}

pub(crate) enum SnapshotOrigin {
    Local,
    Peer,
}

pub(crate) async fn with_lock<T: Send + 'static>(
    directory: &Path,
    action: impl FnOnce(&Replica) -> Result<T> + Send + 'static,
) -> Result<T> {
    let directory = directory.to_owned();
    let result = tokio::task::spawn_blocking(move || action(&lock(&directory)?)).await??;
    Ok(result)
}

pub(crate) fn lock(directory: &Path) -> Result<Replica> {
    let private = directory.join(".vaultemort");
    create_private_directories(&private)?;

    let metadata = fs::symlink_metadata(&private)?;
    let is_private_directory = metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0;
    ensure!(
        is_private_directory,
        "replica state must be a private directory"
    );

    let lock = lock_file(&private.join("replica.lock"))?;
    lock.lock()?;

    Ok(Replica {
        directory: directory.to_owned(),
        private,
        _lock: lock,
    })
}

pub(crate) fn try_lease(replica: &Replica, name: &str) -> Result<Option<File>> {
    let lock = lock_file(&replica.private.join(name))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(crate) fn matches_topic(replica: &Replica, topic: &MeshTopic) -> Result<bool> {
    let Some(bound) = read_private(replica, VAULT_ID_FILE)? else {
        return Ok(true);
    };

    let is_match = bound.trim() == identity::topic_vault_id(topic);
    Ok(is_match)
}

pub(crate) fn bind(replica: &Replica, topic: &MeshTopic) -> Result<()> {
    if read_private(replica, VAULT_ID_FILE)?.is_none() {
        let vault_id = identity::topic_vault_id(topic);
        write_private(replica, VAULT_ID_FILE, vault_id.as_bytes())?;
    }

    Ok(())
}

pub(crate) fn accepted(replica: &Replica, member: &Member) -> Result<Option<Snapshot>> {
    let path = replica.directory.join("vaultemort.json");
    let file = vault_file(&path)?;
    if let VaultFile::Missing = file {
        return Ok(None);
    }

    let bytes = fs::read(path)?;

    if let VaultFile::Link(target) = file {
        let hash = blake3::hash(&bytes);
        let directory = Path::new(".vaultemort");
        let is_named_by_its_hash = target
            == directory.join(snapshot_name(hash, SnapshotOrigin::Local))
            || target == directory.join(snapshot_name(hash, SnapshotOrigin::Peer));
        ensure!(is_named_by_its_hash, "accepted snapshot hash mismatch");
    }

    let vault = vault::verify(&bytes, &identity::vault_id(member), member.root)
        .context("invalid accepted vault")?;
    Ok(Some(Snapshot { vault, bytes }))
}

pub(crate) fn activate(replica: &Replica, bytes: &[u8], origin: SnapshotOrigin) -> Result<String> {
    let active = replica.directory.join("vaultemort.json");
    let previous = fs::read_link(&active).ok();

    let editing_existing_vault = matches!(origin, SnapshotOrigin::Local) && active.try_exists()?;
    if editing_existing_vault {
        let base = replica.private.join(PUBLICATION_BASE);

        // Subsequent unpublished edits need the same signed base for recovery.
        let needs_new_base = !base.try_exists()? || pending_revision(replica)?.is_none();
        if needs_new_base {
            atomic_write(&base, &fs::read(&active)?)?;
        }
    }

    let revision = snapshot_name(blake3::hash(bytes), origin);
    let target = Path::new(".vaultemort").join(&revision);
    atomic_write(&replica.directory.join(&target), bytes)?;

    let staging = TempDir::new_in(&replica.private)?;
    let link = staging.path().join("next");
    symlink(&target, &link)?;
    fs::rename(link, active)?;
    File::open(&replica.directory)?.sync_all()?;

    let Some(old) = previous else {
        return Ok(revision);
    };

    let is_replaced_snapshot = old != target
        && old.parent() == Some(Path::new(".vaultemort"))
        && old.extension().is_some_and(|ext| ext == "json");
    if is_replaced_snapshot {
        let old = replica.directory.join(old);
        let _ = fs::remove_file(old.with_extension("receipt"));
        let _ = fs::remove_file(old);
    }

    Ok(revision)
}

pub(crate) fn active_revision(replica: &Replica) -> Result<Option<PathBuf>> {
    let active = replica.directory.join("vaultemort.json");
    match vault_file(&active)? {
        VaultFile::Missing => Ok(None),
        VaultFile::Link(target) => Ok(Some(target)),
        VaultFile::Plain => {
            let hash = blake3::hash(&fs::read(active)?);
            Ok(Some(PathBuf::from(hash.to_hex().to_string())))
        }
    }
}

pub(crate) fn local_revision(replica: &Replica) -> Result<Option<String>> {
    let active = replica.directory.join("vaultemort.json");
    let VaultFile::Link(target) = vault_file(&active)? else {
        return Ok(None);
    };

    let revision = target
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with("local-"))
        .map(str::to_owned);

    Ok(revision)
}

pub(crate) fn pending_revision(replica: &Replica) -> Result<Option<String>> {
    let revision = local_revision(replica)?;
    let announced = read_private(replica, "announced")?;
    let pending = revision.filter(|name| announced.as_ref() != Some(name));
    Ok(pending)
}

pub(crate) fn broadcast_receipt(replica: &Replica, revision: String) -> Result<BroadcastReceipt> {
    let file = lock_file(&replica.private.join(&revision).with_extension("receipt"))?;
    Ok(BroadcastReceipt { revision, file })
}

pub(crate) fn request_delivery(receipt: &BroadcastReceipt) -> Result<()> {
    receipt.file.try_lock_shared()?;
    Ok(())
}

pub(crate) fn is_delivered(receipt: &BroadcastReceipt) -> io::Result<bool> {
    let delivered = receipt.file.metadata()?.len() != 0;
    Ok(delivered)
}

pub(crate) fn delivery_requested(replica: &Replica) -> Result<bool> {
    let Some(revision) = pending_revision(replica)? else {
        return Ok(false);
    };

    let receipt = broadcast_receipt(replica, revision)?;
    match receipt.file.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(crate) fn mark_announced(
    replica: &Replica,
    receipt: BroadcastReceipt,
    bytes: &[u8],
) -> Result<()> {
    let superseded_by_newer_local =
        local_revision(replica)?.is_some_and(|current| current != receipt.revision);
    if superseded_by_newer_local {
        write_private(replica, PUBLICATION_BASE, bytes)?;
    }

    write_private(replica, "announced", receipt.revision.as_bytes())?;
    receipt.file.set_len(1)?;
    Ok(())
}

pub(crate) fn publication_base(replica: &Replica) -> io::Result<Option<Vec<u8>>> {
    match fs::read(replica.private.join(PUBLICATION_BASE)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn private_path(replica: &Replica) -> &Path {
    &replica.private
}

pub(crate) fn read_private(replica: &Replica, name: &str) -> Result<Option<String>> {
    match fs::read_to_string(replica.private.join(name)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn write_private(replica: &Replica, name: &str, value: &[u8]) -> Result<()> {
    atomic_write(&replica.private.join(name), value)
}

// support
enum VaultFile {
    Missing,
    Plain,
    Link(PathBuf),
}

fn vault_file(path: &Path) -> io::Result<VaultFile> {
    match fs::read_link(path) {
        Ok(target) => Ok(VaultFile::Link(target)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(VaultFile::Missing),
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(VaultFile::Plain),
        Err(error) => Err(error),
    }
}

fn snapshot_name(hash: blake3::Hash, origin: SnapshotOrigin) -> String {
    let origin = match origin {
        SnapshotOrigin::Local => "local",
        SnapshotOrigin::Peer => "peer",
    };
    format!("{origin}-{}.json", hash.to_hex())
}

fn create_private_directories(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    create_private_directories(parent)?;

    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => (),
        Err(error) => return Err(error),
    }

    File::open(parent)?.sync_all()
}

fn lock_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;

    Ok(file)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = path.parent().context("missing replica directory")?;

    let mut next = NamedTempFile::new_in(directory)?;
    next.write_all(bytes)?;
    next.as_file().sync_all()?;

    next.persist(path)?;
    File::open(directory)?.sync_all()?;
    Ok(())
}
