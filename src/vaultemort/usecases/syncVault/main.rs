use super::*;

pub async fn sync_vault_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    sync_once(
        &params.directory,
        &params.agent,
        &params.shutdown,
        &params.report,
    )
    .await?;

    Ok(())
}
