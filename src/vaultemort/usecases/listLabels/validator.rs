use super::*;

pub struct RawParams {
    pub directory: PathBuf,
    pub token: Option<String>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Vault> {
    let reader = member::get(raw_params.token.as_deref())?;
    let vault = vault::open(&raw_params.directory, reader).await?;
    vault::require_admin(&vault)?;

    Ok(vault)
}
