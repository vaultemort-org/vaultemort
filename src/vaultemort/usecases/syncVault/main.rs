use super::*;

pub async fn sync_vault_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    sync_replica(params).await?;

    Ok(())
}

// support
async fn sync_replica(params: Params) -> Result<()> {
    let agent = mesh::open_agent(
        &params.storage,
        &params.member,
        params.schedule,
        params.sync.network,
    )
    .await?;

    sync_once(
        &params.storage,
        &agent,
        &params.sync.shutdown,
        params.sync.report.as_ref(),
    )
    .await?;

    Ok(())
}
