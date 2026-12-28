use crate::utils::{
    encryption,
    identity::{self, Member, SignatureRecord},
};
use anyhow::{Result, ensure};
use iroh::{EndpointId, SecretKey};
use n0_future::time::SystemTime;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const ADMINS_SIGNING_DOMAIN: &[u8] = b"vaultemort:v1:admins\0";
const VAULT_SIGNING_DOMAIN: &[u8] = b"vaultemort:v1:vault\0";
const MAX_METADATA_KEY_BYTES: usize = 512;
const MAX_METADATA_VALUE_BYTES: usize = 16_384;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultContent {
    pub schema_version: u8,
    pub vault_id: String,
    #[serde(with = "u64_as_string")]
    pub admins_version: u64,
    #[serde(with = "u64_as_string")]
    pub version: u64,
    pub admins: BTreeSet<EndpointId>,
    #[serde(with = "unique_map")]
    pub access: BTreeMap<String, BTreeSet<EndpointId>>,
    #[serde(with = "unique_map")]
    pub secrets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedVault {
    #[serde(flatten)]
    pub content: VaultContent,
    pub admins_signature: SignatureRecord,
    pub vault_signature: SignatureRecord,
}

pub(crate) fn initial(vault_id: String, root: EndpointId) -> VaultContent {
    VaultContent {
        schema_version: 1,
        vault_id,
        admins_version: 0,
        version: 0,
        admins: BTreeSet::from([root]),
        access: BTreeMap::new(),
        secrets: BTreeMap::new(),
        metadata: None,
    }
}

pub fn recipients(content: &VaultContent, path: &str) -> BTreeSet<EndpointId> {
    let mut recipients = content.admins.clone();

    for (grant_path, ids) in &content.access {
        if path.starts_with(grant_path) {
            recipients.extend(ids.iter().copied());
        }
    }

    recipients
}

pub fn order(content: &VaultContent) -> (u64, u64) {
    (content.admins_version, content.version)
}

pub fn verify(bytes: &[u8], expected_vault_id: &str, root: EndpointId) -> Result<SignedVault> {
    // Decode the original bytes to reject duplicate keys, then compare against re-encoded JSON
    // to reject non-canonical decimal versions or unsorted arrays.
    let vault: SignedVault = serde_json::from_slice(bytes)?;
    let wire: serde_json::Value = serde_json::from_slice(bytes)?;
    ensure!(
        serde_json::to_value(&vault)? == wire,
        "noncanonical vault field"
    );

    let content = &vault.content;
    let is_this_vault = content.schema_version == 1 && content.vault_id == expected_vault_id;
    ensure!(is_this_vault, "wrong vault identity or schema");

    ensure!(
        vault.admins_signature.signer == root,
        "admin list requires the pinned root"
    );
    ensure!(content.admins.contains(&root), "missing root enrollment");

    let admins_message = admins_payload(content)?;
    identity::verify_signature(&vault.admins_signature, &admins_message)?;

    let signer = vault.vault_signature.signer;
    let is_authorized_signer = signer == root || content.admins.contains(&signer);
    ensure!(is_authorized_signer, "unauthorized vault signer");

    let vault_message = vault_payload(content)?;
    identity::verify_signature(&vault.vault_signature, &vault_message)?;

    validate_entries(content)?;

    Ok(vault)
}

pub(crate) fn is_secret_path(path: &str) -> bool {
    let Some(segments) = path.strip_prefix('/') else {
        return false;
    };

    segments.split('/').all(is_valid_segment)
}

pub(crate) fn is_directory_path(path: &str) -> bool {
    if path == "/" {
        return true;
    }

    let Some(directory) = path.strip_suffix('/') else {
        return false;
    };

    is_secret_path(directory)
}

pub(crate) fn is_metadata_key(key: &str) -> bool {
    if key.is_empty() || key.len() > MAX_METADATA_KEY_BYTES {
        return false;
    }

    if !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return false;
    }

    key.split(':').all(|segment| !segment.is_empty())
}

pub(crate) fn is_metadata_value(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= MAX_METADATA_VALUE_BYTES
}

pub(crate) fn decrypt_secrets_with_changed_readers(
    member: &Member,
    previous: &VaultContent,
    next: &VaultContent,
    secrets_to_encrypt: &mut BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    for (path, ciphertext) in &next.secrets {
        let already_decrypted = secrets_to_encrypt.contains_key(path);
        let readers_unchanged = recipients(next, path) == recipients(previous, path);
        if already_decrypted || readers_unchanged {
            continue;
        }

        let value = encryption::decrypt(ciphertext, &member.secret_key)?;
        secrets_to_encrypt.insert(path.clone(), value);
    }

    Ok(())
}

pub(crate) fn decrypt_metadata(
    content: &VaultContent,
    member: &Member,
) -> Result<BTreeMap<String, String>> {
    let Some(ciphertext) = &content.metadata else {
        return Ok(BTreeMap::new());
    };

    let bytes = encryption::decrypt(ciphertext, &member.secret_key)?;
    let metadata = serde_json::from_slice(&bytes)?;
    Ok(metadata)
}

pub(crate) fn decrypt_metadata_with_changed_admins(
    member: &Member,
    previous: &VaultContent,
    next: &VaultContent,
    staged_metadata: &mut Option<BTreeMap<String, String>>,
) -> Result<()> {
    let unchanged =
        staged_metadata.is_some() || previous.admins == next.admins || next.metadata.is_none();
    if unchanged {
        return Ok(());
    }

    *staged_metadata = Some(decrypt_metadata(next, member)?);
    Ok(())
}

pub(crate) fn is_clock_behind(previous: &SignedVault, next: &VaultContent) -> Result<bool> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs();
    let behind = now < last_version(previous, next);
    Ok(behind)
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn wait_for_next_version(
    previous: Option<&SignedVault>,
    next: &VaultContent,
) -> Result<()> {
    let Some(previous) = previous else {
        return Ok(());
    };

    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let first_available = Duration::from_secs(last_version(previous, next) + 1);
    if now < first_available {
        n0_future::time::sleep((first_available - now).min(Duration::from_secs(1))).await;
    }

    Ok(())
}

pub(crate) fn encrypt_and_sign(
    mut content: VaultContent,
    secrets_to_encrypt: BTreeMap<String, Vec<u8>>,
    metadata_to_encrypt: Option<BTreeMap<String, String>>,
    signer: &SecretKey,
    previous: Option<SignedVault>,
) -> Result<SignedVault> {
    for (path, value) in secrets_to_encrypt {
        let target_recipients = recipients(&content, &path);
        let ciphertext = encryption::encrypt(&value, &target_recipients)?;
        content.secrets.insert(path, ciphertext);
    }

    if let Some(metadata) = metadata_to_encrypt {
        if metadata.is_empty() {
            content.metadata = None;
        } else {
            let bytes = serde_json::to_vec(&metadata)?;
            content.metadata = Some(encryption::encrypt(&bytes, &content.admins)?);
        }
    }

    let mut existing_authorization = None;
    let mut previous_version = 0;

    if let Some(previous) = previous {
        previous_version = last_version(&previous, &content);
        if previous.content.admins == content.admins {
            existing_authorization = Some(previous.admins_signature);
        }
    }

    content.version = next_version(previous_version)?;

    let admins_signature = match existing_authorization {
        Some(signature) => signature,
        None => {
            content.admins_version = content.version;
            let payload = admins_payload(&content)?;
            identity::sign(signer, &payload)
        }
    };

    let payload = vault_payload(&content)?;
    let vault_signature = identity::sign(signer, &payload);

    Ok(SignedVault {
        content,
        admins_signature,
        vault_signature,
    })
}

pub(crate) fn admins_payload(content: &VaultContent) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct AdminsAuthorization<'a> {
        vault_id: &'a str,
        #[serde(with = "u64_as_string")]
        admins_version: u64,
        admins: &'a BTreeSet<EndpointId>,
    }

    let body = canonical_json(&AdminsAuthorization {
        vault_id: &content.vault_id,
        admins_version: content.admins_version,
        admins: &content.admins,
    })?;

    let mut message = Vec::with_capacity(ADMINS_SIGNING_DOMAIN.len() + body.len());
    message.extend_from_slice(ADMINS_SIGNING_DOMAIN);
    message.extend_from_slice(&body);
    Ok(message)
}

pub(crate) fn vault_payload(content: &VaultContent) -> Result<Vec<u8>> {
    let body = canonical_json(content)?;

    let mut message = Vec::with_capacity(VAULT_SIGNING_DOMAIN.len() + body.len());
    message.extend_from_slice(VAULT_SIGNING_DOMAIN);
    message.extend_from_slice(&body);
    Ok(message)
}

// support
fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let value = serde_json::to_value(value)?;
    let bytes = serde_json::to_vec(&value)?;
    Ok(bytes)
}

mod u64_as_string {
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(super) fn serialize<S: Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let text = String::deserialize(deserializer)?;
        let parsed = text.parse().map_err(de::Error::custom)?;
        Ok(parsed)
    }
}

mod unique_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
    use std::{collections::BTreeMap, fmt, marker::PhantomData};

    pub(super) fn serialize<S, V>(
        map: &BTreeMap<String, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        map.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
    where
        D: Deserializer<'de>,
        V: Deserialize<'de>,
    {
        struct UniqueMapVisitor<V>(PhantomData<V>);

        impl<'de, V: Deserialize<'de>> de::Visitor<'de> for UniqueMapVisitor<V> {
            type Value = BTreeMap<String, V>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map with unique keys")
            }

            fn visit_map<A: de::MapAccess<'de>>(
                self,
                mut access: A,
            ) -> Result<Self::Value, A::Error> {
                let mut map = BTreeMap::new();
                while let Some((key, value)) = access.next_entry::<String, V>()? {
                    if map.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate map key"));
                    }
                }
                Ok(map)
            }
        }

        deserializer.deserialize_map(UniqueMapVisitor(PhantomData))
    }
}
fn validate_entries(content: &VaultContent) -> Result<()> {
    for directory in content.access.keys() {
        ensure!(
            is_directory_path(directory),
            "expected an absolute secret path or a directory path ending in /"
        );
    }

    for (path, value) in &content.secrets {
        ensure!(
            is_secret_path(path),
            "expected an absolute secret path or a directory path ending in /"
        );
        encryption::validate_ciphertext(value)?;
    }

    if let Some(metadata) = &content.metadata {
        encryption::validate_ciphertext(metadata)?;
    }

    Ok(())
}

fn is_valid_segment(segment: &str) -> bool {
    let is_reserved = matches!(segment, "" | "." | "..");
    let has_only_allowed_characters = segment
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));

    !is_reserved && has_only_allowed_characters
}

fn last_version(previous: &SignedVault, next: &VaultContent) -> u64 {
    let admins_unchanged = previous.content.admins == next.admins;
    if admins_unchanged {
        return previous.content.version;
    }

    previous.content.admins_version
}

fn next_version(previous_version: u64) -> Result<u64> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let first_available = Duration::from_secs(previous_version + 1);

    #[cfg(not(target_arch = "wasm32"))]
    if now < first_available {
        std::thread::sleep((first_available - now).min(Duration::from_secs(1)));
    }

    let version = now.as_secs().max(first_available.as_secs());
    Ok(version)
}
