use crate::{
    NetworkConfig, PublishError, UsecaseError,
    usecases::{
        add_admin, generate_admin, get_secret,
        publish_vault::{self, Operation, Publication},
    },
    utils::{error::Rejection, identity, storage},
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(crate) struct TestVault {
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub token: Option<String>,
}

pub(crate) struct Signer {
    pub state: TestVault,
    pub id: String,
}

pub(crate) fn rejection<T>(result: anyhow::Result<T>) -> Rejection {
    result
        .err()
        .expect("expected validation to reject this request")
        .downcast()
        .expect("expected a parameter rejection, not a runtime failure")
}

pub(crate) fn root(directory: &Path) -> TestVault {
    let admin = generate_admin::generate_admin_usecase(generate_admin::RawParams {
        token: None,
        network: NetworkConfig::default(),
    })
    .expect("expected a node identity");

    TestVault {
        directory: directory.to_owned(),
        token: Some(identity::token(&admin)),
        network: NetworkConfig {
            mdns: false,
            dns: false,
            relay: iroh::RelayMode::Disabled,
            bind: vec!["127.0.0.1:0".parse().unwrap()],
            probe_port: 0,
            ..Default::default()
        },
    }
}

pub(crate) fn new_signer(state: &TestVault) -> Signer {
    let admin = generate_admin::generate_admin_usecase(generate_admin::RawParams {
        token: state.token.clone(),
        network: NetworkConfig::default(),
    })
    .expect("expected a node identity");

    Signer {
        id: identity::id(&admin).to_string(),
        state: TestVault {
            token: Some(identity::token(&admin)),
            ..state.clone()
        },
    }
}

pub(crate) async fn publish(state: &TestVault, operations: Vec<Operation>) -> Publication {
    match publish_vault::publish_vault_usecase(publish_vault::RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        operations,
        confirm: false,
        report: |_| {},
        expected_version: None,
    })
    .await
    {
        Ok(receipt) => receipt,
        Err(UsecaseError::InvalidParams(e)) => panic!("{e}"),
        Err(UsecaseError::Failure(e)) => panic!("{e:#}"),
    }
}

pub(crate) async fn publish_pending(state: &TestVault, operations: Vec<Operation>) -> u64 {
    let replica = storage::lock(&state.directory).unwrap();
    let busy_mesh_session = storage::try_lease(&replica, "mesh.lock").unwrap().unwrap();
    drop(replica);

    let mut state = state.clone();
    state.network.check_timeout = Duration::ZERO;
    let result = publish_vault::publish_vault_usecase(publish_vault::RawParams {
        directory: state.directory,
        token: state.token,
        network: state.network,
        operations,
        confirm: false,
        report: |_| {},
        expected_version: None,
    })
    .await;
    drop(busy_mesh_session);

    let Err(UsecaseError::Failure(error)) = result else {
        panic!("expected broadcast to fail after commit")
    };
    match error.downcast::<PublishError>().unwrap() {
        PublishError::Broadcast { version, .. } => version,
        error => panic!("{error}"),
    }
}

pub(crate) async fn enroll(root: &TestVault, id: &str) {
    let params = add_admin::RawParams {
        directory: root.directory.clone(),
        token: root.token.clone(),
        network: root.network.clone(),
        id: id.to_owned(),
    };
    match add_admin::add_admin_usecase(params).await {
        Ok(_) => (),
        Err(UsecaseError::InvalidParams(e)) => panic!("{e}"),
        Err(UsecaseError::Failure(e)) => panic!("{e:#}"),
    }
}

pub(crate) async fn read(state: &TestVault, path: &str) -> Option<Vec<u8>> {
    let params = get_secret::RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        sync: false,
        shutdown: CancellationToken::new(),
        report: |_| {},
        path: path.into(),
    };
    match get_secret::get_secret_usecase(params).await {
        Ok(bytes) => Some(bytes),
        Err(UsecaseError::InvalidParams(_)) => None,
        Err(UsecaseError::Failure(e)) => panic!("{e:#}"),
    }
}
