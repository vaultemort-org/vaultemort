use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Vault> {
    let member = member::get(raw_params.token.as_deref())?;

    let vault = vault::open_synced(&raw_params.storage, member, &raw_params.sync).await?;
    Ok(vault)
}
