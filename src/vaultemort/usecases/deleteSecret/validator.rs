use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub path: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub network: NetworkConfig,
    pub path: String,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    if !vault_utils::is_secret_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let admin = member::get(raw_params.token.as_deref())?;
    let vault = vault::open(&raw_params.directory, admin).await?;
    vault::require_admin(&vault)?;

    Ok(Params {
        vault,
        network: raw_params.network,
        path: raw_params.path,
    })
}
