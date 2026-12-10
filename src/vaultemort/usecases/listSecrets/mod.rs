mod main;
mod validator;

use crate::{
    VaultVersion,
    repositories::{
        member, secret,
        vault::{self, Vault},
    },
};
use anyhow::Result;
use std::{collections::BTreeMap, fmt, path::PathBuf};
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<VaultSecrets>;
pub type PathsResult = crate::utils::error::UsecaseResult<Vec<String>>;
pub use main::{list_secret_paths_usecase, list_secrets_usecase};
pub use validator::RawParams;

#[derive(Clone, PartialEq, Eq)]
pub struct VaultSecrets {
    pub vault_id: String,
    pub version: VaultVersion,
    pub secrets: BTreeMap<String, Vec<u8>>,
}

impl fmt::Debug for VaultSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultSecrets")
            .field("vault_id", &self.vault_id)
            .field("version", &self.version)
            .field("secret_count", &self.secrets.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::usecases::publish_vault::Operation;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
