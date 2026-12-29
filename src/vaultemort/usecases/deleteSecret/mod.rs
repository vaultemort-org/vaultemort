mod main;
mod validator;

use crate::{
    Storage, SyncOptions,
    repositories::{
        member, metadata, secret,
        vault::{self, Vault},
    },
    utils::vault as vault_utils,
};
use anyhow::Result;
use validator::parse_params;

pub use crate::repositories::vault::Publication;
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Publication>;
pub use main::delete_secret_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        SignedVault,
        usecases::{list_metadata, publish_vault::Operation},
        utils::storage,
    };
    use serde_json::from_slice;
    use std::{collections::BTreeMap, fs, time::Duration};
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
