use super::*;

pub async fn publish_vault_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let vault = apply_operations(params.vault, params.operations)?;

    let publication = if params.confirm {
        vault::commit_confirmed(vault, &params.sync).await?
    } else {
        vault::commit(vault, &params.sync).await?
    };

    Ok(publication)
}

// support
fn apply_operations(mut vault: Vault, operations: Vec<ValidatedOperation>) -> Result<Vault> {
    for operation in operations {
        match operation {
            ValidatedOperation::Set(path, value) => {
                secret::set(&mut vault, path, value.into_bytes())
            }
            ValidatedOperation::Delete(path) => {
                secret::delete(&mut vault, &path);
                metadata::remove_secret_entries(&mut vault, &path)?;
            }
            ValidatedOperation::AddMember(path, id) => member::add(&mut vault, path, id),
            ValidatedOperation::RemoveMember(path, id) => member::remove(&mut vault, &path, id),
            ValidatedOperation::SetMetadata(key, value) => metadata::set(&mut vault, key, value)?,
            ValidatedOperation::RemoveMetadata(key) => metadata::remove(&mut vault, &key)?,
        }
    }

    Ok(vault)
}
