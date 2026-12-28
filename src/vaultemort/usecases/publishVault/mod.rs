mod main;
mod validator;

use crate::{
    Storage, SyncOptions, VaultVersion,
    repositories::{
        member, mesh, metadata, secret,
        vault::{self, Vault},
    },
    utils::{identity, storage, vault as vault_utils},
};
use anyhow::Result;
use iroh::EndpointId;
use validator::{ValidatedOperation, parse_params};

pub use crate::repositories::mesh::AgentEvent;

pub use crate::repositories::vault::Publication;
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Publication>;
pub use main::publish_vault_usecase;
pub use validator::{Operation, RawParams};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::usecases::{
        get_secret,
        sync_vault::{self, sync_vault_usecase},
    };
    use std::{fs, os::unix::fs::PermissionsExt};
    use std::{sync::Arc, time::Duration};
    use tempfile::tempdir;
    use tokio::{sync::mpsc, time::sleep};

    mod usecase;
    mod validator;
}
