use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub path: String,
    pub id: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub confirm: bool,
    pub sync: SyncOptions,
    pub path: String,
    pub id: EndpointId,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let admin = member::get(raw_params.token.as_deref())?;

    if !vault_utils::is_directory_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let id = identity::parse_id(&raw_params.id).map_err(|_| ParamError::InvalidId)?;

    let vault = vault::open_synced(&raw_params.storage, admin, &raw_params.sync).await?;
    vault::require_admin(&vault)?;

    let confirm = storage::requires_confirmation(&raw_params.storage);

    Ok(Params {
        vault,
        confirm,
        sync: raw_params.sync,
        path: raw_params.path,
        id,
    })
}
