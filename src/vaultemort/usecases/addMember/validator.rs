use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub prefix: String,
    pub id: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub network: NetworkConfig,
    pub prefix: String,
    pub id: EndpointId,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    if !vault_utils::is_prefix(&raw_params.prefix) {
        return Err(ParamError::InvalidPath.into());
    }
    let id = identity::parse_id(&raw_params.id).map_err(|_| ParamError::InvalidId)?;

    let admin = member::get(raw_params.token.as_deref())?;
    let vault = vault::open(&raw_params.directory, admin).await?;
    vault::require_admin(&vault)?;

    Ok(Params {
        vault,
        network: raw_params.network,
        prefix: raw_params.prefix,
        id,
    })
}
