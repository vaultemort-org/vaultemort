use super::*;

pub async fn list_members_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;

    let members = member::list(&vault);

    Ok(members)
}
