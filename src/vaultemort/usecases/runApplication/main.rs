use super::*;

pub async fn run_application_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    if params.refresh {
        mesh::refresh(&params.storage, &params.member, &params.sync).await?;
    }

    let (_, ready) = watch::channel(true);
    let status = supervise(
        &params.storage,
        &params.member,
        params.app,
        ready,
        params.sync.shutdown,
        None,
    )
    .await?;

    Ok(status)
}
