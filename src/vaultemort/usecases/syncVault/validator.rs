use super::*;

pub struct RawParams {
    pub confirm: Option<iroh_blobs::Hash>,
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
}

pub(super) struct Params {
    pub storage: Storage,
    pub member: Member,
    pub schedule: Schedule,
    pub sync: SyncOptions,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let member = member::get(raw_params.token.as_deref())?;
    vault::check_topic(&raw_params.storage, &member).await?;

    if raw_params.sync.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    let schedule = raw_params.confirm.map_or(Schedule::Once, Schedule::Confirm);

    Ok(Params {
        storage: raw_params.storage,
        member,
        schedule,
        sync: raw_params.sync,
    })
}
