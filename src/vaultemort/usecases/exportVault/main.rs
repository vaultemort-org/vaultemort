use super::*;

pub async fn export_vault_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;

    let json = vault::raw_json(&vault)?;
    Ok(json)
}
