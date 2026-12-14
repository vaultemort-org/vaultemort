use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub add_to: Option<String>,
}

pub(super) struct Params {
    pub requester: Member,
    pub peers: Vec<EndpointId>,
    pub registration: Option<Registration>,
}

pub(super) struct Registration {
    pub vault: Vault,
    pub network: NetworkConfig,
    pub path: String,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let token = raw_params.token.as_deref();
    let peers: Vec<EndpointId> = raw_params
        .network
        .peers
        .iter()
        .map(|addr| addr.id)
        .collect();

    let Some(path) = raw_params.add_to else {
        return Ok(Params {
            requester: member::get(token)?,
            peers,
            registration: None,
        });
    };

    if !vault_utils::is_directory_path(&path) {
        return Err(ParamError::InvalidPath.into());
    }

    let admin = member::get(token)?;
    let requester = admin.clone();
    let vault = vault::open(&raw_params.directory, admin).await?;
    vault::require_admin(&vault)?;

    let registration = Registration {
        vault,
        network: raw_params.network,
        path,
    };

    Ok(Params {
        requester,
        peers,
        registration: Some(registration),
    })
}
