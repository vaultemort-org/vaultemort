use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub shutdown: CancellationToken,
    pub prefix: String,
    pub command: Vec<OsString>,
}

pub(super) struct Params {
    pub directory: PathBuf,
    pub shutdown: CancellationToken,
    pub member: Member,
    pub app: Application,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let missing_program = raw_params
        .command
        .first()
        .is_none_or(|program| program.is_empty());
    if missing_program {
        return Err(ParamError::InvalidCommand.into());
    }
    if !vault_utils::is_prefix(&raw_params.prefix) {
        return Err(ParamError::InvalidPath.into());
    }

    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.directory, &member).await?;

    let app = Application {
        prefix: raw_params.prefix,
        command: raw_params.command,
    };

    Ok(Params {
        directory: raw_params.directory,
        shutdown: raw_params.shutdown,
        member,
        app,
    })
}
