use super::*;

pub async fn list_admins_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let admins = admin::list(&params.vault);
    Ok(admins)
}
