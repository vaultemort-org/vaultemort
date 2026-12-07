mod main;
mod validator;

use crate::{
    repositories::{
        member,
        secret::{self, ReadableSecret},
        vault,
    },
    utils::vault as vault_utils,
};
use anyhow::Result;
use std::path::PathBuf;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Vec<u8>>;
pub use main::get_secret_usecase;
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
