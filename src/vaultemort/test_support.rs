use crate::{
    NetworkConfig, Storage, SyncOptions, UsecaseError,
    usecases::{
        add_admin, generate_admin, get_secret,
        publish_vault::{self, Operation, Publication},
    },
    utils::{error::Rejection, identity},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct TestVault {
    pub vault_file: PathBuf,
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
        vault_file: directory.join("vaultemort.json"),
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
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        operations,
        confirm: false,
        expected_version: None,
    })
    .await
    {
        Ok(receipt) => receipt,
        Err(UsecaseError::InvalidParams(e)) => panic!("{e}"),
        Err(UsecaseError::Failure(e)) => panic!("{e:#}"),
    }
}

pub(crate) async fn enroll(root: &TestVault, id: &str) {
    let params = add_admin::RawParams {
        storage: Storage::file(&root.vault_file),
        token: root.token.clone(),
        sync: SyncOptions::new(root.network.clone()),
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
        sync: SyncOptions::default(),
        refresh: false,
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        path: path.into(),
    };
    match get_secret::get_secret_usecase(params).await {
        Ok(bytes) => Some(bytes),
        Err(UsecaseError::InvalidParams(_)) => None,
        Err(UsecaseError::Failure(e)) => panic!("{e:#}"),
    }
}
