mod main;
mod validator;

use crate::repositories::{
    member, secret,
    vault::{self, Vault},
};
use crate::{Storage, SyncOptions};
use anyhow::Result;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Vec<String>>;
pub use main::list_secret_paths_usecase;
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
