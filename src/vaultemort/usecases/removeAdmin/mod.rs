mod main;
mod validator;

use crate::{
    NetworkConfig,
    repositories::{
        admin, member,
        vault::{self, Vault},
    },
    utils::identity,
};
use anyhow::Result;
use iroh::EndpointId;
use std::path::PathBuf;
use validator::parse_params;

pub use crate::repositories::vault::Publication;
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Publication>;
pub use main::remove_admin_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        SignedVault,
        usecases::publish_vault::{self, Operation, publish_vault_usecase},
        utils::encryption,
    };
    use serde_json::from_slice;
    use std::fs;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
