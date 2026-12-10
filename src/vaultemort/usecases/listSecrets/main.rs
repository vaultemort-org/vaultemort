use super::*;

pub async fn list_secrets_usecase(raw_params: RawParams) -> UsecaseResult {
    let vault = parse_params(raw_params).await?;
    let vault_id = vault::id(&vault);
    let version = vault::version(&vault);
    let secrets = secret::list(&vault)?;

    Ok(VaultSecrets {
        vault_id,
        version,
        secrets,
    })
}

pub async fn list_secret_paths_usecase(raw_params: RawParams) -> PathsResult {
    let vault = parse_params(raw_params).await?;
    let paths = secret::list_paths(&vault);

    Ok(paths)
}
