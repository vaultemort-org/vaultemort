mod main;
mod validator;

use crate::{
    Member, Storage, SyncOptions,
    repositories::{member, mesh, secret, vault},
    utils::vault as vault_utils,
};
use anyhow::Result;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Vec<u8>>;
pub use main::get_secret_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{SyncError, usecases::publish_vault::Operation, utils::identity};
    use std::time::Duration;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
