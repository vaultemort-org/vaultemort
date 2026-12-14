use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub id: String,
}

pub(super) struct Params {
    pub vault: Vault,
    pub sync: SyncOptions,
    pub id: EndpointId,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let root = member::get(raw_params.token.as_deref())?;
    admin::require_root(&root)?;

    let id = identity::parse_id(&raw_params.id).map_err(|_| ParamError::InvalidId)?;
    admin::require_removable(&root, id)?;

    let vault = vault::open_for_update(&raw_params.storage, root, &raw_params.sync).await?;

    Ok(Params {
        vault,
        sync: raw_params.sync,
        id,
    })
}
