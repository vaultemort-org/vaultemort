use super::*;

#[derive(Clone, Copy)]
pub enum SyncMode {
    Live,
    Interval,
}

pub struct RawParams<F> {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub shutdown: CancellationToken,
    pub report: F,
    pub sync: SyncMode,
    pub interval: Option<Duration>,
    pub prefix: Option<String>,
    pub command: Vec<OsString>,
}

pub(super) struct Params<F> {
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub schedule: Schedule,
    pub shutdown: CancellationToken,
    pub report: F,
    pub member: Member,
    pub application: Option<Application>,
}

pub(super) async fn parse_params<F>(raw_params: RawParams<F>) -> Result<Params<F>> {
    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.directory, &member).await?;

    let application = parse_application(raw_params.prefix, raw_params.command)?;

    if raw_params.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    let schedule = parse_schedule(raw_params.sync, raw_params.interval)?;

    Ok(Params {
        directory: raw_params.directory,
        network: raw_params.network,
        schedule,
        shutdown: raw_params.shutdown,
        report: raw_params.report,
        member,
        application,
    })
}

// support
fn parse_schedule(sync: SyncMode, interval: Option<Duration>) -> Result<Schedule, ParamError> {
    if let SyncMode::Live = sync {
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

fn parse_application(
    prefix: Option<String>,
    command: Vec<OsString>,
) -> Result<Option<Application>, ParamError> {
    let runs_without_application = prefix.is_none() && command.is_empty();
    if runs_without_application {
        return Ok(None);
    }

    let Some(prefix) = prefix else {
        return Err(ParamError::InvalidCommand);
    };

    let missing_program = command.first().is_none_or(|program| program.is_empty());
    if missing_program {
        return Err(ParamError::InvalidCommand);
    }

    if !vault_utils::is_prefix(&prefix) {
        return Err(ParamError::InvalidPath);
    }

    Ok(Some(Application { prefix, command }))
}
