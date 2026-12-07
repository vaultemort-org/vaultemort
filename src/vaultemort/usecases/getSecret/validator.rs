use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub path: String,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<ReadableSecret> {
    if !vault_utils::is_secret_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let member = member::get(raw_params.token.as_deref())?;
    let vault = vault::open(&raw_params.directory, member).await?;

    secret::get(&vault, &raw_params.path)
}
