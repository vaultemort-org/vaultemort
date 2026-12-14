use super::*;

pub struct RawParams<F> {
    pub confirm: Option<iroh_blobs::Hash>,
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub shutdown: CancellationToken,
    pub report: F,
}

pub(super) struct Params<F> {
    pub schedule: Schedule,
    pub directory: PathBuf,
    pub member: Member,
    pub network: NetworkConfig,
    pub shutdown: CancellationToken,
    pub report: F,
}

pub(super) async fn parse_params<F>(raw_params: RawParams<F>) -> Result<Params<F>> {
    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.directory, &member).await?;

    if raw_params.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    Ok(Params {
        schedule: raw_params.confirm.map_or(Schedule::Once, Schedule::Confirm),
        directory: raw_params.directory,
        member,
        network: raw_params.network,
        shutdown: raw_params.shutdown,
        report: raw_params.report,
    })
}
