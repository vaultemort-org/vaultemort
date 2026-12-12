use super::*;

pub(crate) fn list(vault: &Vault) -> Result<BTreeMap<String, String>> {
    let labels = match &vault.staged_labels {
        Some(labels) => labels.clone(),
        None => vault_utils::decrypt_labels(&vault.content, &vault.member)?,
    };

    let listed = labels
        .into_iter()
        .map(|(id, label)| (id.to_string(), label))
        .collect();
    Ok(listed)
}

pub(crate) fn set(vault: &mut Vault, id: EndpointId, label: String) -> Result<()> {
    let labels = ensure_staged_labels(vault)?;
    labels.insert(id, label);
    Ok(())
}

pub(crate) fn remove(vault: &mut Vault, id: &EndpointId) -> Result<()> {
    let labels = ensure_staged_labels(vault)?;
    labels.remove(id);
    Ok(())
}

// support
fn ensure_staged_labels(vault: &mut Vault) -> Result<&mut BTreeMap<EndpointId, String>> {
    match &mut vault.staged_labels {
        Some(labels) => Ok(labels),
        slot @ None => Ok(slot.insert(vault_utils::decrypt_labels(&vault.content, &vault.member)?)),
    }
}
