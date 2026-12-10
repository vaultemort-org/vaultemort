use super::*;

pub async fn vault_status_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;
    let status = vault::status(&vault);

    Ok(status)
}
