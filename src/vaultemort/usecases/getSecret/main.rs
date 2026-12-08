use super::*;

pub async fn get_secret_usecase(raw_params: RawParams) -> UsecaseResult {
    let secret = parse_params(raw_params).await?;
    let value = secret::read(secret)?;

    Ok(value)
}
