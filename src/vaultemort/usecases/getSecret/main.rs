use super::*;

pub async fn get_secret_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    if params.sync {
        sync_replica_or_fail_if_interrupted(&params).await?;
    }

    let value = read_secret(&params.directory, params.member, &params.path).await?;
    Ok(value)
}

// support
async fn sync_replica_or_fail_if_interrupted(
    params: &Params<impl Fn(AgentEvent) + Sync>,
) -> Result<()> {
    let agent = mesh::open_agent(
        &params.directory,
        &params.member,
        Schedule::Once,
        params.network.clone(),
    )
    .await?;

    sync_once(&params.directory, &agent, &params.shutdown, &params.report).await?;

    if params.shutdown.is_cancelled() {
        bail!("synchronization cancelled");
    }

    Ok(())
}

async fn read_secret(directory: &Path, member: Member, path: &str) -> Result<Vec<u8>> {
    let vault = vault::open(directory, member).await?;
    let secret = secret::get(&vault, path)?;

    let value = secret::read(secret)?;
    Ok(value)
}
