mod main;
mod validator;

use crate::{
    Member,
    repositories::{
        application::{Application, supervise},
        member, vault,
    },
    utils::vault as vault_utils,
};
use anyhow::Result;
use std::{ffi::OsString, path::PathBuf};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<i32>;
pub use main::run_application_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use nix::{errno::Errno, sys::signal::killpg, unistd::Pid};
    use std::{fs, time::Duration};
    use tempfile::tempdir;
    use tokio::{
        join,
        time::{sleep, timeout},
    };

    mod usecase;
    mod validator;
}
