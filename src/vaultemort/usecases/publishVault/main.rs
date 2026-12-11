use super::*;

pub async fn publish_vault_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let mut vault = params.vault;
    for operation in params.operations {
        match operation {
            ValidatedOperation::Set(path, value) => {
                secret::set(&mut vault, path, value.into_bytes())
            }
            ValidatedOperation::Delete(path) => secret::delete(&mut vault, &path),
            ValidatedOperation::AddMember(prefix, id) => member::add(&mut vault, prefix, id),
            ValidatedOperation::RemoveMember(prefix, id) => member::remove(&mut vault, &prefix, id),
            ValidatedOperation::SetLabel(id, text) => label::set(&mut vault, id, text)?,
            ValidatedOperation::RemoveLabel(id) => label::remove(&mut vault, &id)?,
        }
    }

    let publication = vault::commit(vault, &params.network).await?;
    Ok(publication)
}
