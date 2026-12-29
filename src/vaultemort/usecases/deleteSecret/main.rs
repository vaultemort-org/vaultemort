use super::*;

pub async fn delete_secret_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let mut vault = params.vault;
    secret::delete(&mut vault, &params.path);
    metadata::remove_secret_entries(&mut vault, &params.path)?;

    let publication = vault::commit(vault, &params.sync).await?;
    Ok(publication)
}
