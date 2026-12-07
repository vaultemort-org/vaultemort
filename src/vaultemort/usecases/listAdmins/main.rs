use super::*;

pub async fn list_admins_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;

    let admins = admin::list(&vault);

    Ok(admins)
}
