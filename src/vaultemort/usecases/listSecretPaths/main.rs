use super::*;

pub async fn list_secret_paths_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;
    let paths = secret::list_paths(&vault);

    Ok(paths)
}
