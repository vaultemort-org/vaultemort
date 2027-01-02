use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Rejection {
    #[error("invalid node ID")]
    InvalidId,
    #[error("metadata key must be 1-512 printable ASCII bytes in non-empty ':'-separated segments")]
    InvalidMetadataKey,
    #[error("metadata value must not be blank and must be at most 16384 bytes")]
    InvalidMetadataValue,
    #[error("a token must be <root_id>[.<peer_id>...].<mesh_topic_id>.<secret_key>")]
    InvalidToken,
    #[error("the signer is not authorized for this change")]
    Unauthorized,
    #[error("this replica is bound to a different vault")]
    WrongVault,
    #[error("no accepted vault in this replica")]
    MissingVault,
    #[error("in-memory storage requires peer confirmation; --no-confirm is not supported")]
    MemoryConfirmation,
    #[error("local synchronization requires a file replica; memory:// is not supported")]
    LocalMemoryStorage,
    #[error("this secret does not exist or is not readable with this identity")]
    UnreadableSecret,
    #[error("the local clock is behind the accepted version")]
    ClockBehind,
    #[error("expected an absolute secret path or a directory path ending in /")]
    InvalidPath,
    #[error("a pinned root's enrollment cannot be removed")]
    RootEnrollment,
    #[error("expected a directory path and a nonempty application command together")]
    InvalidCommand,
    #[error("synchronization durations must be greater than zero")]
    InvalidDuration,
    #[error("--interval requires interval synchronization")]
    UnexpectedInterval,
    #[error("another agent already owns this replica")]
    AgentRunning,
}

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("synchronization cancelled")]
    Cancelled,
    #[error("in-memory storage cannot initialize a vault; synchronize with an existing peer first")]
    MissingPeer,
}

#[derive(Debug, Error)]
pub(crate) enum StorageError {
    #[error("the vault changed since it was read")]
    Stale,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("the vault file stayed locked by another process for 5s")]
    Locked,
    #[error("another broadcast is still running")]
    BroadcastRunning,
}

#[derive(Debug, Error)]
pub enum UsecaseError {
    #[error(transparent)]
    InvalidParams(#[from] Rejection),
    #[error(transparent)]
    Failure(anyhow::Error),
}

pub type UsecaseResult<T> = std::result::Result<T, UsecaseError>;

// support
impl From<anyhow::Error> for UsecaseError {
    fn from(error: anyhow::Error) -> Self {
        error
            .downcast::<Rejection>()
            .map_or_else(Self::Failure, Self::InvalidParams)
    }
}
