mod main;
mod validator;

use crate::{
    Member, Storage, SyncOptions,
    repositories::{
        application::{Application, supervise},
        member,
        mesh::{self, Schedule, synchronize},
        vault,
    },
    utils::vault as vault_utils,
};
use anyhow::Result;
use std::{ffi::OsString, time::Duration};
use tokio::{join, sync::watch};
use validator::{Params, parse_params};

pub use crate::repositories::mesh::{AgentEvent, NetworkConfig};
pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub use iroh::{EndpointAddr, EndpointId, RelayMode};
pub type UsecaseResult = crate::utils::error::UsecaseResult<i32>;
pub use main::start_agent_usecase;
pub use validator::{RawParams, SyncMode};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{
        MeshTopic, SignedVault, repositories::vault::accept_publication,
        usecases::publish_vault::Operation, utils::identity,
    };
    use anyhow::Context;
    use iroh::{Endpoint, endpoint::presets, protocol::Router};
    use iroh_blobs::{ALPN as BLOBS_ALPN, BlobsProtocol, Hash, store::mem::MemStore};
    use iroh_docs::engine::LiveEvent;
    use iroh_docs::{ALPN as DOCS_ALPN, AuthorId, Capability, api::Doc, protocol::Docs};
    use iroh_gossip::{ALPN as GOSSIP_ALPN, net::Gossip};
    use n0_future::StreamExt;
    use serde_json::from_slice;
    use std::{fs, net::UdpSocket, path::Path, sync::Arc};
    use tempfile::tempdir;
    use tokio::{
        spawn,
        sync::mpsc,
        task::JoinHandle,
        time::{sleep, timeout},
    };
    use tokio_util::sync::CancellationToken;

    mod recovery;
    mod usecase;
    mod validator;

    // support
    fn agent_request<F: Fn(AgentEvent) + Sync + Send + 'static>(
        vault: &TestVault,
        shutdown: CancellationToken,
        report: F,
    ) -> RawParams {
        RawParams {
            storage: Storage::file(&vault.vault_file),
            token: vault.token.clone(),
            sync: SyncOptions {
                network: vault.network.clone(),
                shutdown,
                report: Arc::new(report),
            },
            mode: SyncMode::Live,
            interval: None,
            path: None,
            command: Vec::new(),
        }
    }
}
