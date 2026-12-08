use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub id: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub network: NetworkConfig,
    pub id: EndpointId,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let id = identity::parse_id(&raw_params.id).map_err(|_| ParamError::InvalidId)?;

    let root = member::get(raw_params.token.as_deref())?;
    admin::require_root(&root)?;
    admin::require_removable(&root, id)?;

    let vault = vault::open(&raw_params.directory, root).await?;

    Ok(Params {
        vault,
        network: raw_params.network,
        id,
    })
}
