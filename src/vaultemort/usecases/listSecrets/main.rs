use super::*;

pub async fn list_secrets_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let vault_id = vault::id(&params.vault);
    let version = vault::version(&params.vault);
    let secrets = secret::list(&params.vault)?;

    Ok(VaultSecrets {
        vault_id,
        version,
        secrets,
    })
}
