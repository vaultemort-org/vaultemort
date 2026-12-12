use super::*;

pub async fn remove_member_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let mut vault = params.vault;
    member::remove(&mut vault, &params.prefix, params.id);
    let publication = vault::commit(vault, &params.network, None).await?;

    Ok(publication)
}
