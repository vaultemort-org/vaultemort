use super::*;

pub async fn get_secret_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    if params.refresh {
        mesh::refresh(&params.storage, &params.member, &params.sync).await?;
    } else {
        mesh::sync_if_empty(&params.storage, &params.member, &params.sync).await?;
    }

    let vault = vault::open(&params.storage, params.member).await?;

    // A refresh can change the reader's grants.
    let secret = secret::get(&vault, &params.path)?;

    let value = secret::read(secret)?;
    Ok(value)
}
