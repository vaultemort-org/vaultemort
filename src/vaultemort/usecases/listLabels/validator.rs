use super::*;

pub struct RawParams {
    pub storage: Storage,
    pub sync: SyncOptions,
    pub token: Option<String>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Vault> {
    let reader = member::get(raw_params.token.as_deref())?;

    let vault = vault::open_synced(&raw_params.storage, reader, &raw_params.sync).await?;
    vault::require_admin(&vault)?;

    Ok(vault)
}
