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
    pub directory: PathBuf,
    pub agent: Arc<Agent>,
    pub shutdown: CancellationToken,
    pub report: F,
}

pub(super) async fn parse_params<F>(raw_params: RawParams<F>) -> Result<Params<F>> {
    let member = member::get(raw_params.token.as_deref())?;

    if raw_params.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    let agent = mesh::open_agent(
        &raw_params.directory,
        &member,
        raw_params.confirm.map_or(Schedule::Once, Schedule::Confirm),
        raw_params.network,
    )
    .await?;

    Ok(Params {
        directory: raw_params.directory,
        agent,
        shutdown: raw_params.shutdown,
        report: raw_params.report,
    })
}
