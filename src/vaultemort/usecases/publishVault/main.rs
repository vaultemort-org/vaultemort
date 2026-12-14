use super::*;

pub async fn publish_vault_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let vault = apply_operations(params.vault, params.operations)?;
    let publication = vault::commit(
        vault,
        &params.network,
        params.confirm.then_some(&params.report),
    )
    .await?;

    Ok(publication)
}

fn apply_operations(mut vault: Vault, operations: Vec<ValidatedOperation>) -> Result<Vault> {
    for operation in operations {
        match operation {
            ValidatedOperation::Set(path, value) => {
                secret::set(&mut vault, path, value.into_bytes())
            }
            ValidatedOperation::Delete(path) => secret::delete(&mut vault, &path),
            ValidatedOperation::AddMember(path, id) => member::add(&mut vault, path, id),
            ValidatedOperation::RemoveMember(path, id) => member::remove(&mut vault, &path, id),
            ValidatedOperation::SetLabel(id, text) => label::set(&mut vault, id, text)?,
            ValidatedOperation::RemoveLabel(id) => label::remove(&mut vault, &id)?,
        }
    }

    Ok(vault)
}
