use super::*;

#[derive(Clone, Copy)]
pub enum SyncMode {
    Live,
    Interval,
}

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub mode: SyncMode,
    pub interval: Option<Duration>,
    pub path: Option<String>,
    pub command: Vec<OsString>,
}

pub(super) struct Params {
    pub storage: Storage,
    pub sync: SyncOptions,
    pub schedule: Schedule,
    pub member: Member,
    #[cfg(not(target_arch = "wasm32"))]
    pub application: Option<Application>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.storage, &member).await?;

    #[cfg(not(target_arch = "wasm32"))]
    let application = parse_application(raw_params.path, raw_params.command)?;
    #[cfg(target_arch = "wasm32")]
    reject_application(raw_params.path, raw_params.command)?;

    if raw_params.sync.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    let schedule = parse_schedule(raw_params.mode, raw_params.interval)?;

    Ok(Params {
        storage: raw_params.storage,
        schedule,
        sync: raw_params.sync,
        member,
        #[cfg(not(target_arch = "wasm32"))]
        application,
    })
}

// support
fn parse_schedule(mode: SyncMode, interval: Option<Duration>) -> Result<Schedule, ParamError> {
    if let SyncMode::Live = mode {
        if interval.is_some() {
            return Err(ParamError::UnexpectedInterval);
        }

        return Ok(Schedule::Live);
    }

    if interval.is_some_and(|period| period.is_zero()) {
        return Err(ParamError::InvalidDuration);
    }

    Ok(Schedule::Interval(interval))
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_application(
    path: Option<String>,
    command: Vec<OsString>,
) -> Result<Option<Application>, ParamError> {
    let runs_without_application = path.is_none() && command.is_empty();
    if runs_without_application {
        return Ok(None);
    }

    let Some(path) = path else {
        return Err(ParamError::InvalidCommand);
    };

    let missing_program = command.first().is_none_or(|program| program.is_empty());
    if missing_program {
        return Err(ParamError::InvalidCommand);
    }

    if !vault_utils::is_directory_path(&path) {
        return Err(ParamError::InvalidPath);
    }

    Ok(Some(Application { path, command }))
}

#[cfg(target_arch = "wasm32")]
fn reject_application(path: Option<String>, command: Vec<OsString>) -> Result<(), ParamError> {
    if path.is_some() || !command.is_empty() {
        return Err(ParamError::InvalidCommand);
    }

    Ok(())
}
