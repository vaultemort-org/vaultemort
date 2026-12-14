use super::*;

pub(crate) async fn check_topic(storage: &Storage, member: &Member) -> Result<()> {
    if !storage::has_state(storage).await? {
        return Ok(());
    }

    let topic = member.topic.clone();

    storage::with_lock(storage, move |replica| {
        ensure!(
            storage::matches_topic(replica, &topic)?,
            Rejection::WrongVault
        );
        Ok(())
    })
    .await?;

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

pub(crate) async fn open(storage: &Storage, member: Member) -> Result<Vault> {
    let handle = storage.clone();

    let vault = storage::with_lock(storage, move |replica| {
        load_vault(replica, handle, member, false)
    })
    .await?;

    Ok(vault)
}

pub(crate) async fn open_or_create(storage: &Storage, member: Member) -> Result<Vault> {
    let handle = storage.clone();

    let vault = storage::with_lock(storage, move |replica| {
        load_vault(replica, handle, member, true)
    })
    .await?;

    Ok(vault)
}

pub(crate) async fn read_changed(
    storage: &Storage,
    member: &Member,
    previous: Option<Hash>,
) -> Result<Option<Vault>> {
    let handle = storage.clone();
    let member = member.clone();

    let changed = storage::with_lock(storage, move |replica| {
        let current = storage::active_revision(replica);
        let nothing_new = current.is_none() || current == previous;
        if nothing_new {
            return Ok(None);
        }

        load_vault(replica, handle, member, false).map(Some)
    })
    .await?;

    Ok(changed)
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

pub(crate) async fn commit(vault: Vault, sync: &SyncOptions, confirm: bool) -> Result<Publication> {
    let draft = sign(vault).await?;

    let publication = publish(draft, sync, confirm).await?;
    Ok(publication)
}

pub(crate) async fn sign(vault: Vault) -> Result<SignedDraft> {
    let draft = tokio::task::spawn_blocking(move || seal(vault)).await??;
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

    let reader = member.clone();
    storage::with_lock(&storage, move |replica| {
        ensure!(
            storage::active_revision(replica) == base,
            PublishError::StaleDraft
        );
        ensure!(
            storage::matches_topic(replica, &reader.topic)?,
            PublishError::StaleDraft
        );

        storage::accepted(replica, &reader)?;
        storage::activate(replica, bytes)?;
        Ok(())
    })
    .await?;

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
) -> Result<bool> {
    let member = member.clone();
    let bytes = bytes.to_vec();

    let rejection = storage::with_lock(storage, move |replica| {
        if !storage::matches_topic(replica, &member.topic)? {
            return Ok(Some("publication belongs to another vault"));
        }

        let Ok(candidate) = vault_utils::verify(&bytes, &identity::vault_id(&member), member.root)
        else {
            return Ok(Some("invalid signed publication for this replica"));
        };

        if let Some(accepted) = storage::accepted(replica, &member)? {
            if accepted.bytes == bytes {
                return Ok(None);
            }

            if !supersedes(&member, &candidate.content, &accepted.vault.content) {
                return Ok(Some(
                    "the selected publication is older or conflicts with the accepted version",
                ));
            }
        }

        storage::activate(replica, bytes)?;
        Ok(None)
    })
    .await?;

    if let Some(reason) = rejection {
        report(reason.to_owned());
        return Ok(false);
    }

    Ok(true)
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
    replica: &Replica,
    storage: Storage,
    member: Member,
    create_if_missing: bool,
) -> Result<Vault> {
    ensure!(
        storage::matches_topic(replica, &member.topic)?,
        Rejection::WrongVault
    );

    let previous = storage::accepted(replica, &member)?.map(|accepted| accepted.vault);

    let content = match &previous {
        Some(vault) => vault.content.clone(),
        None if !create_if_missing => return Err(Rejection::MissingVault.into()),
        None if matches!(storage, Storage::Memory(_)) => {
            return Err(mesh::SyncError::MissingPeer.into());
        }
        None if !identity::is_root(&member) => return Err(Rejection::Unauthorized.into()),
        None => vault_utils::initial(identity::vault_id(&member), member.root),
    };

    let revision = storage::active_revision(replica);
    let staged_secrets = BTreeMap::new();

    Ok(Vault {
        storage,
        member,
        content,
        previous,
        revision,
        staged_secrets,
        staged_labels: None,
    })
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

        vault_utils::decrypt_labels_with_changed_admins(
            &vault.member,
            &previous.content,
            &vault.content,
            &mut vault.staged_labels,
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
        vault.staged_labels,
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
        base: vault.revision,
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
