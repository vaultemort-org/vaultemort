mod main;
mod validator;

use crate::repositories::{
    member,
    vault::{self, Vault},
};
use crate::{Storage, SyncOptions};
use anyhow::Result;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Vec<(String, String)>>;
pub use main::list_members_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{usecases::publish_vault::Operation, utils::identity};
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
