mod main;
mod validator;

use crate::repositories::{
    member,
    vault::{self, Vault},
};
use crate::{Storage, SyncOptions};
use anyhow::Result;
use validator::parse_params;

pub use crate::repositories::vault::VaultStatus;
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<VaultStatus>;
pub use main::vault_status_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::usecases::publish_vault::Operation;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
