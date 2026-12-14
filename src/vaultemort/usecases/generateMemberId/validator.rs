use super::*;

pub struct RawParams {
    pub token: Option<String>,
    pub storage: Storage,
    pub sync: SyncOptions,
    pub add_to: Option<String>,
}

pub(super) struct Params {
    pub requester: Member,
    pub sync: SyncOptions,
    pub registration: Option<Registration>,
}

pub(super) struct Registration {
    pub vault: Vault,
    pub confirm: bool,
    pub path: String,
}

pub(super) async fn parse_params(raw_params: RawParams) -> Result<Params> {
    let requester = member::get(raw_params.token.as_deref())?;

    let Some(path) = raw_params.add_to else {
        return Ok(Params {
            requester,
            sync: raw_params.sync,
            registration: None,
        });
    };

    if !vault_utils::is_directory_path(&path) {
        return Err(ParamError::InvalidPath.into());
    }

    let vault =
        vault::open_synced(&raw_params.storage, requester.clone(), &raw_params.sync).await?;
    vault::require_admin(&vault)?;

    let confirm = storage::requires_confirmation(&raw_params.storage);

    let registration = Registration {
        vault,
        confirm,
        path,
    };

    Ok(Params {
        requester,
        sync: raw_params.sync,
        registration: Some(registration),
    })
}
