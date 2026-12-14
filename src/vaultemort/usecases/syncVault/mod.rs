mod main;
mod validator;

use crate::{
    Member,
    repositories::{
        member,
        mesh::{self, Schedule, sync_once},
        vault,
    },
};
use anyhow::Result;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;
use validator::{Params, parse_params};

pub use crate::repositories::mesh::{AgentEvent, NetworkConfig};
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<()>;
pub use main::sync_vault_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::usecases::{
        publish_vault::Operation,
        start_agent::{self, SyncMode, start_agent_usecase},
    };
    use crate::utils::identity;
    use std::time::Duration;
    use tempfile::tempdir;
    use tokio::{sync::mpsc, time::timeout};

    mod usecase;
    mod validator;
}
