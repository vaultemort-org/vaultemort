use super::*;

pub async fn export_vault_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let json = vault::raw_json(&params.vault)?;
    Ok(json)
}
