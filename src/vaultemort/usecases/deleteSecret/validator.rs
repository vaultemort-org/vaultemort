use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub path: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub sync: SyncOptions,
    pub path: String,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let admin = member::get(raw_params.token.as_deref())?;

    if !vault_utils::is_secret_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let vault = vault::open_for_update(&raw_params.storage, admin, &raw_params.sync).await?;

    Ok(Params {
        vault,
        sync: raw_params.sync,
        path: raw_params.path,
    })
}
