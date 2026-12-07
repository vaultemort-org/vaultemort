use super::*;

pub async fn run_application_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let (_, ready) = watch::channel(true);
    let status = supervise(
        &params.directory,
        &params.member,
        params.app,
        ready,
        params.shutdown,
        None,
    )
    .await?;

    Ok(status)
}
