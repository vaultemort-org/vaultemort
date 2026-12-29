mod main;
mod validator;

use crate::repositories::{
    member, metadata,
    vault::{self, Vault},
};
use crate::{Storage, SyncOptions};
use anyhow::Result;
use std::collections::BTreeMap;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<BTreeMap<String, String>>;
pub use main::list_metadata_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        usecases::{publish_vault::Operation, remove_admin},
        utils::identity,
    };
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
