use super::*;

pub async fn add_admin_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let mut vault = params.vault;
    admin::add(&mut vault, params.id)?;

    let publication = vault::commit(vault, &params.sync, params.confirm).await?;
    Ok(publication)
}
