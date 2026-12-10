use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Vault> {
    let member = member::get(raw_params.token.as_deref())?;
    vault::open(&raw_params.directory, member).await
}
