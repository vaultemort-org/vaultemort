mod main;
mod validator;

use crate::{
    Member, PublishError, Storage, SyncOptions,
    repositories::{
        member,
        vault::{self, Vault},
    },
    utils::{identity, storage, vault as vault_utils},
};
use anyhow::{Error, Result};
use std::fmt;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Member>;
pub use main::generate_member_id_usecase;
pub use validator::RawParams;

// support
#[derive(thiserror::Error)]
#[error("member grant committed")]
pub struct RegistrationFailure {
    pub member: Member,
    #[source]
    pub error: Error,
}

impl fmt::Debug for RegistrationFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RegistrationFailure")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        NetworkConfig, SignedVault,
        usecases::{get_secret, publish_vault::Operation},
    };
    use serde_json::from_slice;
    use std::fs;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
