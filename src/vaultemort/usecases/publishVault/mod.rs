mod main;
mod validator;

use crate::{
    NetworkConfig, VaultVersion,
    repositories::{
        label, member, secret,
        vault::{self, Vault},
    },
    utils::{identity, vault as vault_utils},
};
use anyhow::Result;
use iroh::EndpointId;
use std::path::PathBuf;
use validator::{ValidatedOperation, parse_params};

pub use crate::repositories::vault::Publication;
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Publication>;
pub use main::publish_vault_usecase;
pub use validator::{Operation, RawParams};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::usecases::get_secret;
    use std::{fs, os::unix::fs::PermissionsExt};
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
