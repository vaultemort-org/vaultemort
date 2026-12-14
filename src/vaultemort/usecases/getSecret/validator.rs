use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub path: String,
    pub refresh: bool,
}

pub(super) struct Params {
    pub member: Member,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub path: String,
    pub refresh: bool,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    if !vault_utils::is_secret_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.storage, &member).await?;

    mesh::check_sync_timeout(&raw_params.storage, &raw_params.sync, raw_params.refresh).await?;

    Ok(Params {
        member,
        storage: raw_params.storage,
        sync: raw_params.sync,
        path: raw_params.path,
        refresh: raw_params.refresh,
    })
}
