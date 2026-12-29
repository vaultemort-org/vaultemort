use super::*;

pub struct RawParams {
    pub storage: Storage,
    pub sync: SyncOptions,
    pub token: Option<String>,
    pub prefix: Option<String>,
}

pub(super) struct Params {
    pub vault: Vault,
    pub prefix: Option<String>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let reader = member::get(raw_params.token.as_deref())?;

    let vault = vault::open_synced(&raw_params.storage, reader, &raw_params.sync).await?;
    vault::require_admin(&vault)?;

    Ok(Params {
        vault,
        prefix: raw_params.prefix,
    })
}
