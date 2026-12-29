use super::*;

pub async fn list_metadata_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let entries = metadata::list(&params.vault, params.prefix.as_deref())?;
    Ok(entries)
}
