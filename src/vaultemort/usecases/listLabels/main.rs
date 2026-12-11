use super::*;

pub async fn list_labels_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;

    let labels = label::list(&vault)?;

    Ok(labels)
}
