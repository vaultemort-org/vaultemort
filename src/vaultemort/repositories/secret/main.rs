use super::*;

pub(crate) fn read(secret: ReadableSecret) -> Result<Vec<u8>> {
    match secret {
        ReadableSecret::Staged(value) => Ok(value),
        ReadableSecret::Encrypted {
            ciphertext,
            secret_key,
        } => encryption::decrypt(&ciphertext, &secret_key),
    }
}

pub(crate) fn get(vault: &Vault, path: &str) -> Result<ReadableSecret> {
    let id = identity::id(&vault.member);
    let is_recipient = vault_utils::recipients(&vault.content, path).contains(&id);
    ensure!(is_recipient, Rejection::UnreadableSecret);

    if let Some(plaintext) = vault.staged_secrets.get(path) {
        return Ok(ReadableSecret::Staged(plaintext.clone()));
    }

    let ciphertext = vault
        .content
        .secrets
        .get(path)
        .ok_or(Rejection::UnreadableSecret)?;

    Ok(ReadableSecret::Encrypted {
        ciphertext: ciphertext.clone(),
        secret_key: Box::new(vault.member.secret_key.clone()),
    })
}

pub(crate) fn list(vault: &Vault) -> Result<BTreeMap<String, Vec<u8>>> {
    let id = identity::id(&vault.member);
    let mut secrets = BTreeMap::new();

    for (path, ciphertext) in &vault.content.secrets {
        let is_recipient = vault_utils::recipients(&vault.content, path).contains(&id);
        if !is_recipient {
            continue;
        }

        let value = encryption::decrypt(ciphertext, &vault.member.secret_key)?;
        secrets.insert(path.clone(), value);
    }

    Ok(secrets)
}

pub(crate) fn list_paths(vault: &Vault) -> Vec<String> {
    let id = identity::id(&vault.member);
    vault
        .content
        .secrets
        .keys()
        .filter(|path| vault_utils::recipients(&vault.content, path).contains(&id))
        .cloned()
        .collect()
}

pub(crate) fn set(vault: &mut Vault, path: String, value: Vec<u8>) {
    vault.staged_secrets.insert(path, value);
}

pub(crate) fn delete(vault: &mut Vault, path: &str) {
    vault.staged_secrets.remove(path);
    vault.content.secrets.remove(path);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn changed_environment(
    storage: &Storage,
    member: &Member,
    path: &str,
    previous: Option<Hash>,
) -> Result<Option<(Hash, Environment)>> {
    let Some(vault) = vault::read_changed(storage, member, previous).await? else {
        return Ok(None);
    };

    let id = identity::id(&vault.member);
    let mut environment = Environment::new();

    for (secret_path, ciphertext) in &vault.content.secrets {
        let is_readable_app_secret = secret_path.starts_with(path)
            && vault_utils::recipients(&vault.content, secret_path).contains(&id);
        if !is_readable_app_secret {
            continue;
        }

        let (_, name) = secret_path
            .rsplit_once('/')
            .context("invalid secret path")?;
        let value = encryption::decrypt(ciphertext, &vault.member.secret_key)?;
        ensure!(!value.contains(&0), "environment value contains a NUL byte");

        environment.insert(name.to_owned(), OsString::from_vec(value));
    }

    let revision = vault
        .snapshot
        .revision
        .context("missing accepted revision")?;

    Ok(Some((revision, environment)))
}
