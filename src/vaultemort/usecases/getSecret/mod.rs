mod main;
mod validator;

use crate::{
    Member,
    repositories::{
        member,
        mesh::{self, Schedule, sync_once},
        secret, vault,
    },
    utils::vault as vault_utils,
};
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;
use validator::{Params, parse_params};

pub use crate::repositories::mesh::{AgentEvent, NetworkConfig};
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Vec<u8>>;
pub use main::get_secret_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{usecases::publish_vault::Operation, utils::identity};
    use std::time::Duration;
    use tempfile::tempdir;

    mod usecase;
    mod validator;
}
