use super::*;

pub async fn sync_vault_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    sync_replica(params).await?;

    Ok(())
}

// support
async fn sync_replica(params: Params<impl Fn(AgentEvent) + Sync>) -> Result<()> {
    let agent = mesh::open_agent(
        &params.directory,
        &params.member,
        params.schedule,
        params.network,
    )
    .await?;

    sync_once(&params.directory, &agent, &params.shutdown, &params.report).await?;

    Ok(())
}
