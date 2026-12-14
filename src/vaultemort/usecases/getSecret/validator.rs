use super::*;

pub struct RawParams<F> {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub sync: bool,
    pub shutdown: CancellationToken,
    pub report: F,
    pub path: String,
}

pub(super) struct Params<F> {
    pub directory: PathBuf,
    pub member: Member,
    pub network: NetworkConfig,
    pub sync: bool,
    pub shutdown: CancellationToken,
    pub report: F,
    pub path: String,
}

pub(super) async fn parse_params<F>(raw_params: RawParams<F>) -> Result<Params<F>> {
    if !vault_utils::is_secret_path(&raw_params.path) {
        return Err(ParamError::InvalidPath.into());
    }

    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.directory, &member).await?;

    if raw_params.sync && raw_params.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    Ok(Params {
        directory: raw_params.directory,
        member,
        network: raw_params.network,
        sync: raw_params.sync,
        shutdown: raw_params.shutdown,
        report: raw_params.report,
        path: raw_params.path,
    })
}
