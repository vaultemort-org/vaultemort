mod main;
mod validator;

use crate::repositories::{
    member,
    mesh::{self, Schedule, sync_once},
    vault,
};
use crate::{Member, Storage, SyncOptions};
use anyhow::Result;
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
        get_secret,
        publish_vault::{self, Operation},
        start_agent::{self, SyncMode, start_agent_usecase},
    };
    use crate::{SyncError, utils::identity};
    use std::{fs, path::Path, sync::Arc, time::Duration};
    use tempfile::tempdir;
    use tokio::{sync::mpsc, time::timeout};
    use tokio_util::sync::{CancellationToken, DropGuard};

    mod usecase;
    mod validator;
}
