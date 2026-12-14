use super::*;

pub(super) fn parse_path(value: &str) -> Result<PathBuf> {
    let path = if value.starts_with("file://") {
        let url = Url::parse(value)?;
        ensure!(
            url.query().is_none() && url.fragment().is_none(),
            "file URIs cannot contain a query or fragment"
        );

        url.to_file_path()
            .map_err(|_| anyhow!("expected a local file URI"))?
    } else {
        ensure!(
            !value.starts_with("//") && !value.contains(":/"),
            "expected a local filename, file:///path/to/vault.json or memory://"
        );
        PathBuf::from(value)
    };

    validate_path(&path)?;
    Ok(path)
}

pub(super) fn lock(path: &Path) -> Result<FileReplica> {
    validate_path(path)?;
    create_private_directories(parent(path))?;
    let lock = lock_transaction(path)?;

    let bytes = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(mut file) => {
            ensure!(file.metadata()?.is_file(), "expected a regular vault file");
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Some(bytes)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };

    let path = path.to_owned();

    Ok(FileReplica {
        path,
        bytes,
        _lock: lock,
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn try_lease(path: &Path, kind: LeaseKind) -> Result<Option<Lease>> {
    let lock = open_lock(path)?;
    let offset = match kind {
        LeaseKind::Agent => 1,
        LeaseKind::Broadcast => 2,
    };
    let range = lock_range(offset);

    match fcntl(&lock, FcntlArg::F_OFD_SETLK(&range)) {
        Ok(_) => Ok(Some(Lease::File { _lock: lock })),
        Err(Errno::EAGAIN | Errno::EACCES) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(super) fn try_lease(path: &Path, kind: LeaseKind) -> Result<Option<Lease>> {
    let lock = open_lock(path)?;
    if matches!(kind, LeaseKind::Broadcast) {
        return Ok(Some(Lease::File { _lock: lock }));
    }

    match lock.try_lock() {
        Ok(()) => Ok(Some(Lease::File { _lock: lock })),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(super) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = parent(path);
    let mut next = NamedTempFile::new_in(directory)?;
    next.write_all(bytes)?;
    next.as_file().sync_all()?;

    next.persist(path)?;
    File::open(directory)?.sync_all()?;
    Ok(())
}

// support
fn validate_path(path: &Path) -> Result<()> {
    let name = path.as_os_str().as_encoded_bytes();
    ensure!(
        path.file_name().is_some()
            && !name.ends_with(b"/")
            && !name.ends_with(b"/.")
            && !path.is_dir(),
        "expected a vault filename, not a directory"
    );

    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn lock_transaction(path: &Path) -> Result<File> {
    let lock = open_lock(path)?;
    let range = lock_range(0);
    fcntl(&lock, FcntlArg::F_OFD_SETLKW(&range))?;
    Ok(lock)
}

// Open file description locks can cover bytes beyond EOF without writing them.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn lock_range(offset: libc::off_t) -> libc::flock {
    libc::flock {
        l_type: libc::F_WRLCK as _,
        l_whence: libc::SEEK_SET as _,
        l_start: offset,
        l_len: 1,
        l_pid: 0,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn lock_transaction(path: &Path) -> Result<File> {
    let lock = File::open(parent(path))?;
    lock.lock()?;
    Ok(lock)
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn open_lock(path: &Path) -> io::Result<File> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(name)
}

fn create_private_directories(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }

    let parent = parent(path);
    create_private_directories(parent)?;

    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => (),
        Err(error) => return Err(error),
    }

    File::open(parent)?.sync_all()
}
