use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
}

pub(super) struct Params {
    pub vault: Vault,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let member = member::get(raw_params.token.as_deref())?;

    let vault = vault::open_synced(&raw_params.storage, member, &raw_params.sync).await?;

    Ok(Params { vault })
}
