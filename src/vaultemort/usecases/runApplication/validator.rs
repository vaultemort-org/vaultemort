use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub path: String,
    pub command: Vec<OsString>,
}

pub(super) struct Params {
    pub storage: Storage,
    pub sync: SyncOptions,
    pub refresh: bool,
    pub member: Member,
    pub app: Application,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let member = member::get(raw_params.token.as_deref())?;

    let missing_program = raw_params
        .command
        .first()
        .is_none_or(|program| program.is_empty());
    if missing_program {
        return Err(ParamError::InvalidCommand.into());
    }

    if !vault_utils::is_directory_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    vault::check_topic(&raw_params.storage, &member).await?;

    let refresh = mesh::should_refresh(&raw_params.storage, &raw_params.sync, false).await?;
    let app = Application {
        path: raw_params.path,
        command: raw_params.command,
    };

    Ok(Params {
        storage: raw_params.storage,
        sync: raw_params.sync,
        refresh,
        member,
        app,
    })
}
