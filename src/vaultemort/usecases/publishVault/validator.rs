use super::*;

pub enum Operation {
    Set(String, String),
    Delete(String),
    AddMember(String, String),
    RemoveMember(String, String),
    SetMetadata(String, String),
    RemoveMetadata(String),
}

pub(super) enum ValidatedOperation {
    Set(String, String),
    Delete(String),
    AddMember(String, EndpointId),
    RemoveMember(String, EndpointId),
    SetMetadata(String, String),
    RemoveMetadata(String),
}

pub struct RawParams {
    pub confirm: bool,
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub operations: Vec<Operation>,
    pub expected_version: Option<VaultVersion>,
}

pub(super) struct Params {
    pub confirm: bool,
    pub sync: SyncOptions,
    pub vault: Vault,
    pub operations: Vec<ValidatedOperation>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let admin = member::get(raw_params.token.as_deref())?;

    if !raw_params.confirm && storage::requires_confirmation(&raw_params.storage) {
        return Err(ParamError::MemoryConfirmation.into());
    }

    if raw_params.confirm && raw_params.sync.network.check_timeout.is_zero() {
        return Err(ParamError::InvalidDuration.into());
    }

    let operations = validate_operations(raw_params.operations)?;

    mesh::sync_if_empty(&raw_params.storage, &admin, &raw_params.sync).await?;
    let vault = vault::open_or_create(&raw_params.storage, admin).await?;
    vault::require_admin(&vault)?;

    if let Some(expected_version) = raw_params.expected_version {
        vault::require_version(&vault, expected_version)?;
    }

    Ok(Params {
        confirm: raw_params.confirm,
        vault,
        sync: raw_params.sync,
        operations,
    })
}

// support
fn validate_operations(operations: Vec<Operation>) -> Result<Vec<ValidatedOperation>, ParamError> {
    let mut validated = Vec::with_capacity(operations.len());
    for operation in operations {
        match operation {
            Operation::Set(path, value) => {
                if !vault_utils::is_secret_path(&path) {
                    return Err(ParamError::InvalidPath);
                }

                validated.push(ValidatedOperation::Set(path, value));
            }
            Operation::Delete(path) => {
                if !vault_utils::is_secret_path(&path) {
                    return Err(ParamError::InvalidPath);
                }

                validated.push(ValidatedOperation::Delete(path));
            }
            Operation::AddMember(path, id) => {
                if !vault_utils::is_directory_path(&path) {
                    return Err(ParamError::InvalidPath);
                }

                let id = identity::parse_id(&id).map_err(|_| ParamError::InvalidId)?;
                validated.push(ValidatedOperation::AddMember(path, id));
            }
            Operation::RemoveMember(path, id) => {
                if !vault_utils::is_directory_path(&path) {
                    return Err(ParamError::InvalidPath);
                }

                let id = identity::parse_id(&id).map_err(|_| ParamError::InvalidId)?;
                validated.push(ValidatedOperation::RemoveMember(path, id));
            }
            Operation::SetMetadata(key, value) => {
                if !vault_utils::is_metadata_key(&key) {
                    return Err(ParamError::InvalidMetadataKey);
                }

                if !vault_utils::is_metadata_value(&value) {
                    return Err(ParamError::InvalidMetadataValue);
                }

                validated.push(ValidatedOperation::SetMetadata(key, value));
            }
            Operation::RemoveMetadata(key) => {
                if !vault_utils::is_metadata_key(&key) {
                    return Err(ParamError::InvalidMetadataKey);
                }

                validated.push(ValidatedOperation::RemoveMetadata(key));
            }
        }
    }

    Ok(validated)
}
