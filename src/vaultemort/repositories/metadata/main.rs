use super::*;

pub(crate) fn list(vault: &Vault, prefix: Option<&str>) -> Result<BTreeMap<String, String>> {
    let entries = match &vault.staged_metadata {
        Some(entries) => entries.clone(),
        None => vault_utils::decrypt_metadata(&vault.content, &vault.member)?,
    };

    let Some(prefix) = prefix else {
        return Ok(entries);
    };

    let mut filtered = BTreeMap::new();
    for (key, value) in entries {
        if key.starts_with(prefix) {
            filtered.insert(key, value);
        }
    }

    Ok(filtered)
}

pub(crate) fn set(vault: &mut Vault, key: String, value: String) -> Result<()> {
    let entries = ensure_staged_metadata(vault)?;
    entries.insert(key, value);
    Ok(())
}

pub(crate) fn remove(vault: &mut Vault, key: &str) -> Result<()> {
    let entries = ensure_staged_metadata(vault)?;
    entries.remove(key);
    Ok(())
}

pub(crate) fn remove_secret_entries(vault: &mut Vault, secret_path: &str) -> Result<()> {
    let prefix = format!("secret:{secret_path}:");
    let entries = ensure_staged_metadata(vault)?;
    entries.retain(|key, _| !key.starts_with(&prefix));
    Ok(())
}

// support
fn ensure_staged_metadata(vault: &mut Vault) -> Result<&mut BTreeMap<String, String>> {
    match &mut vault.staged_metadata {
        Some(entries) => Ok(entries),
        slot @ None => {
            let entries = vault_utils::decrypt_metadata(&vault.content, &vault.member)?;
            Ok(slot.insert(entries))
        }
    }
}
