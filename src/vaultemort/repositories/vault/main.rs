use super::*;

pub(crate) async fn check_topic(storage: &Storage, member: &Member) -> Result<()> {
    if !storage::has_state(storage).await? {
        return Ok(());
    }

    let snapshot = storage::read(storage).await?;

    ensure!(
        matches_topic(&snapshot, &member.topic)?,
        Rejection::WrongVault
    );
    Ok(())
}

pub(crate) async fn open_synced(
    storage: &Storage,
    member: Member,
    sync: &SyncOptions,
) -> Result<Vault> {
    mesh::sync_if_empty(storage, &member, sync).await?;

    let vault = open(storage, member).await?;
    Ok(vault)
}

pub(crate) async fn open_for_update(
    storage: &Storage,
    member: Member,
    sync: &SyncOptions,
) -> Result<Vault> {
    if storage::requires_confirmation(storage) && sync.network.check_timeout.is_zero() {
        return Err(Rejection::InvalidDuration.into());
    }

    let vault = open_synced(storage, member, sync).await?;
    require_admin(&vault)?;

    Ok(vault)
}

pub(crate) async fn open(storage: &Storage, member: Member) -> Result<Vault> {
    let snapshot = storage::read(storage).await?;

    let vault = load_vault(snapshot, storage.clone(), member, false)?;
    Ok(vault)
}

pub(crate) async fn open_or_create(storage: &Storage, member: Member) -> Result<Vault> {
    let snapshot = storage::read(storage).await?;

    let vault = load_vault(snapshot, storage.clone(), member, true)?;
    Ok(vault)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn read_changed(
    storage: &Storage,
    member: &Member,
    previous: Option<Hash>,
) -> Result<Option<Vault>> {
    let snapshot = storage::read(storage).await?;

    let nothing_new = snapshot.revision.is_none() || snapshot.revision == previous;
    if nothing_new {
        return Ok(None);
    }

    let vault = load_vault(snapshot, storage.clone(), member.clone(), false)?;
    Ok(Some(vault))
}

pub(crate) async fn read_accepted(
    storage: &Storage,
    member: &Member,
) -> Result<Option<AcceptedVault>> {
    let snapshot = storage::read(storage).await?;

    ensure!(
        matches_topic(&snapshot, &member.topic)?,
        Rejection::WrongVault
    );

    let vault = verify_accepted(&snapshot, member)?;

    let accepted = vault
        .zip(snapshot.bytes)
        .map(|(vault, bytes)| AcceptedVault { vault, bytes });
    Ok(accepted)
}

pub(crate) fn is_admin(vault: &Vault) -> bool {
    let id = identity::id(&vault.member);
    let is_enrolled_admin = vault
        .previous
        .as_ref()
        .is_some_and(|signed| signed.content.admins.contains(&id));

    identity::is_root(&vault.member) || is_enrolled_admin
}

pub(crate) fn require_admin(vault: &Vault) -> Result<(), Rejection> {
    if !is_admin(vault) {
        return Err(Rejection::Unauthorized);
    }

    Ok(())
}

pub(crate) fn raw_json(vault: &Vault) -> Result<String> {
    let bytes = vault
        .snapshot
        .bytes
        .as_deref()
        .context("opened vault is missing raw bytes")?;
    let json = std::str::from_utf8(bytes)
        .context("vault bytes are not valid UTF-8")?
        .to_owned();

    Ok(json)
}

pub(crate) fn id(vault: &Vault) -> String {
    vault.content.vault_id.clone()
}

pub(crate) fn version(vault: &Vault) -> VaultVersion {
    VaultVersion {
        admins_version: vault.content.admins_version,
        version: vault.content.version,
    }
}

pub(crate) fn require_version(vault: &Vault, expected: VaultVersion) -> Result<()> {
    let current = version(vault);
    let is_expected = current == expected;
    ensure!(is_expected, PublishError::StaleDraft);
    Ok(())
}

pub(crate) fn status(vault: &Vault) -> VaultStatus {
    VaultStatus {
        vault_id: id(vault),
        version: version(vault),
        secret_count: vault.content.secrets.len(),
        admin_count: vault.content.admins.len(),
        is_admin: is_admin(vault),
    }
}

// In-memory replicas have no local copy to fall back on, so a peer must confirm.
pub(crate) async fn commit(vault: Vault, sync: &SyncOptions) -> Result<Publication> {
    let confirm = storage::requires_confirmation(&vault.storage);
    let draft = sign(vault).await?;

    let publication = publish(draft, sync, confirm).await?;
    Ok(publication)
}

pub(crate) async fn commit_confirmed(vault: Vault, sync: &SyncOptions) -> Result<Publication> {
    let draft = sign(vault).await?;

    let publication = publish(draft, sync, true).await?;
    Ok(publication)
}

pub(crate) async fn sign(vault: Vault) -> Result<SignedDraft> {
    #[cfg(not(target_arch = "wasm32"))]
    let draft = tokio::task::spawn_blocking(move || seal(vault)).await??;
    #[cfg(target_arch = "wasm32")]
    let draft = {
        vault_utils::wait_for_next_version(vault.previous.as_ref(), &vault.content).await?;
        seal(vault)?
    };
    Ok(draft)
}

pub(crate) async fn publish(
    draft: SignedDraft,
    sync: &SyncOptions,
    confirm: bool,
) -> Result<Publication> {
    let SignedDraft {
        storage,
        member,
        base,
        bytes,
        admins_version,
        version,
    } = draft;

    let hash = Hash::new(&bytes);
    let agent = if confirm {
        let schedule = mesh::Schedule::Confirm(hash);
        let agent = mesh::open_agent(&storage, &member, schedule, sync.network.clone()).await?;
        Some(agent)
    } else {
        None
    };

    ensure!(!sync.shutdown.is_cancelled(), mesh::SyncError::Cancelled);

    storage::write(&storage, &base, bytes)
        .await
        .map_err(stale_draft)?;

    if let Some(agent) = agent {
        wait_for_confirmation(&storage, &agent, sync, version).await?;
    } else {
        mesh::broadcast(&storage, &sync.network, &member)
            .await
            .map_err(|source| PublishError::Broadcast { version, source })?;
    }

    let vault_id = identity::vault_id(&member);

    Ok(Publication {
        hash,
        admins_version,
        version,
        vault_id,
    })
}

pub(crate) async fn accept_publication(
    storage: &Storage,
    member: &Member,
    bytes: &[u8],
    report: impl Fn(String),
) -> Result<Acceptance> {
    let snapshot = storage::read(storage).await?;

    if !matches_topic(&snapshot, &member.topic)? {
        report("publication belongs to another vault".to_owned());
        return Ok(Acceptance::Rejected);
    }

    let Ok(candidate) = vault_utils::verify(bytes, &identity::vault_id(member), member.root) else {
        report("invalid signed publication for this replica".to_owned());
        return Ok(Acceptance::Rejected);
    };

    let candidate_version = VaultVersion {
        admins_version: candidate.content.admins_version,
        version: candidate.content.version,
    };

    if snapshot.bytes.as_deref() == Some(bytes) {
        return Ok(Acceptance::Accepted(candidate_version));
    }

    // Adopt the selected JSON encoding only when the entire signed vault matches.
    if let Some(accepted) = verify_accepted(&snapshot, member)?
        && candidate != accepted
        && !supersedes(member, &candidate.content, &accepted.content)
    {
        report(
            "the selected publication is older or conflicts with the accepted version".to_owned(),
        );
        return Ok(Acceptance::Rejected);
    }

    match storage::write(storage, &snapshot, bytes.to_vec()).await {
        Ok(()) => Ok(Acceptance::Accepted(candidate_version)),
        Err(error) if is_stale(&error) => {
            report("the local vault changed while accepting a publication".to_owned());
            Ok(Acceptance::Stale)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn supersedes(
    member: &Member,
    candidate: &VaultContent,
    current: &VaultContent,
) -> bool {
    if vault_utils::order(candidate) <= vault_utils::order(current) {
        return false;
    }

    let same_authorization = candidate.admins_version == current.admins_version;
    if same_authorization {
        return candidate.admins == current.admins;
    }

    preserves_root_enrollment(member, current, candidate)
}

// support
async fn wait_for_confirmation(
    storage: &Storage,
    agent: &Arc<mesh::Agent>,
    sync: &SyncOptions,
    version: u64,
) -> Result<()> {
    mesh::sync_once(storage, agent, &sync.shutdown, sync.report.as_ref())
        .await
        .map_err(|source| match source.downcast_ref() {
            Some(PublishError::StaleDraft) => source,
            _ => PublishError::Unconfirmed { version, source }.into(),
        })
}

fn load_vault(
    snapshot: Snapshot,
    storage: Storage,
    member: Member,
    create_if_missing: bool,
) -> Result<Vault> {
    ensure!(
        matches_topic(&snapshot, &member.topic)?,
        Rejection::WrongVault
    );

    let previous = verify_accepted(&snapshot, &member)?;

    let content = match &previous {
        Some(vault) => vault.content.clone(),
        None if !create_if_missing => return Err(Rejection::MissingVault.into()),
        None if matches!(storage, Storage::Memory(_)) => {
            return Err(mesh::SyncError::MissingPeer.into());
        }
        None if !identity::is_root(&member) => return Err(Rejection::Unauthorized.into()),
        None => vault_utils::initial(identity::vault_id(&member), member.root),
    };

    let staged_secrets = BTreeMap::new();

    Ok(Vault {
        storage,
        member,
        content,
        previous,
        snapshot,
        staged_secrets,
        staged_metadata: None,
    })
}

fn matches_topic(snapshot: &Snapshot, topic: &MeshTopic) -> Result<bool> {
    #[derive(Deserialize)]
    struct Header {
        vault_id: String,
    }

    let Some(bytes) = &snapshot.bytes else {
        return Ok(true);
    };

    let header: Header = serde_json::from_slice(bytes)?;
    let matches = header.vault_id == identity::topic_vault_id(topic);
    Ok(matches)
}

fn verify_accepted(snapshot: &Snapshot, member: &Member) -> Result<Option<SignedVault>> {
    let Some(bytes) = &snapshot.bytes else {
        return Ok(None);
    };

    let vault = vault_utils::verify(bytes, &identity::vault_id(member), member.root)
        .context("invalid accepted vault")?;
    Ok(Some(vault))
}

fn stale_draft(error: anyhow::Error) -> anyhow::Error {
    if is_stale(&error) {
        return PublishError::StaleDraft.into();
    }

    error
}

fn is_stale(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(StorageError::Stale))
}

fn seal(mut vault: Vault) -> Result<SignedDraft> {
    require_admin(&vault)?;

    if let Some(previous) = &vault.previous {
        let admins_changed = previous.content.admins != vault.content.admins;
        if admins_changed {
            ensure!(identity::is_root(&vault.member), Rejection::Unauthorized);
            ensure!(
                preserves_root_enrollment(&vault.member, &previous.content, &vault.content),
                Rejection::RootEnrollment
            );
        }

        vault_utils::decrypt_secrets_with_changed_readers(
            &vault.member,
            &previous.content,
            &vault.content,
            &mut vault.staged_secrets,
        )
        .map_err(|_| Rejection::UnreadableSecret)?;

        vault_utils::decrypt_metadata_with_changed_admins(
            &vault.member,
            &previous.content,
            &vault.content,
            &mut vault.staged_metadata,
        )
        .map_err(|_| Rejection::Unauthorized)?;

        ensure!(
            !vault_utils::is_clock_behind(previous, &vault.content)?,
            Rejection::ClockBehind
        );
    }

    let signed = vault_utils::encrypt_and_sign(
        vault.content,
        vault.staged_secrets,
        vault.staged_metadata,
        &vault.member.secret_key,
        vault.previous,
    )?;
    let bytes = serde_json::to_vec(&signed)?;
    vault_utils::verify(
        &bytes,
        &identity::vault_id(&vault.member),
        vault.member.root,
    )?;

    Ok(SignedDraft {
        storage: vault.storage,
        member: vault.member,
        base: vault.snapshot,
        bytes,
        admins_version: signed.content.admins_version,
        version: signed.content.version,
    })
}

fn preserves_root_enrollment(
    member: &Member,
    previous: &VaultContent,
    next: &VaultContent,
) -> bool {
    !previous.admins.contains(&member.root) || next.admins.contains(&member.root)
}
