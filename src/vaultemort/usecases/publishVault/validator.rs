use super::*;

pub enum Operation {
    Set(String, String),
    Delete(String),
    AddMember(String, String),
    RemoveMember(String, String),
}

pub(super) enum ValidatedOperation {
    Set(String, String),
    Delete(String),
    AddMember(String, EndpointId),
    RemoveMember(String, EndpointId),
}

pub struct RawParams {
    pub token: Option<String>,
    pub directory: PathBuf,
    pub network: NetworkConfig,
    pub operations: Vec<Operation>,
    pub expected_version: Option<VaultVersion>,
}

pub(super) struct Params {
    pub vault: Vault,
    pub network: NetworkConfig,
    pub operations: Vec<ValidatedOperation>,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let admin = member::get(raw_params.token.as_deref())?;
    let operations = validate_operations(raw_params.operations)?;

    let vault = vault::open_or_create(&raw_params.directory, admin).await?;
    vault::require_admin(&vault)?;

    if let Some(expected_version) = raw_params.expected_version {
        vault::require_version(&vault, expected_version)?;
    }

    Ok(Params {
        vault,
        network: raw_params.network,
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
            Operation::AddMember(prefix, id) => {
                if !vault_utils::is_prefix(&prefix) {
                    return Err(ParamError::InvalidPath);
                }
                let id = identity::parse_id(&id).map_err(|_| ParamError::InvalidId)?;
                validated.push(ValidatedOperation::AddMember(prefix, id));
            }
            Operation::RemoveMember(prefix, id) => {
                if !vault_utils::is_prefix(&prefix) {
                    return Err(ParamError::InvalidPath);
                }
                let id = identity::parse_id(&id).map_err(|_| ParamError::InvalidId)?;
                validated.push(ValidatedOperation::RemoveMember(prefix, id));
            }
        }
    }

    Ok(validated)
}
