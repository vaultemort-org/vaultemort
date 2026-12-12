use super::*;

pub(super) async fn publish_newer_local_vault(
    directory: &Path,
    member: &Member,
    mesh: &Mesh,
) -> Result<bool> {
    let reader = member.clone();
    let (local, revision, pending) = storage::with_lock(directory, move |replica| {
        Ok((
            storage::accepted(replica, &reader)?,
            storage::active_revision(replica)?,
            storage::pending_revision(replica)?
                .map(|revision| storage::broadcast_receipt(replica, revision))
                .transpose()?,
        ))
    })
    .await?;

    let Some(local) = local else {
        return Ok(false);
    };

    let selected = net::selected_hash(mesh).await?;
    let mut should_publish = true;

    if let Some(hash) = selected {
        let Some(bytes) =
            read_or_restore_selected_blob(mesh, hash, directory, &local.bytes).await?
        else {
            return Ok(false);
        };

        let local_is_selected = hash == Hash::new(&local.bytes);
        if local_is_selected {
            if pending.is_some() && net::selected_hash(mesh).await? == selected {
                net::connect(mesh).await?;
                mark_announced(directory, pending, local.bytes).await?;
            }
            return Ok(false);
        }

        should_publish = match vault_utils::verify(&bytes, &identity::vault_id(member), member.root)
        {
            Err(_) => pending.is_some(),
            Ok(peer) if peer.content == local.vault.content => pending.is_some(),
            Ok(peer) => supersedes(member, &local.vault.content, &peer.content),
        };
    }

    if !should_publish {
        return Ok(false);
    }

    let selection_changed = net::selected_hash(mesh).await? != selected;
    if selection_changed {
        return Ok(false);
    }

    let active_revision = storage::with_lock(directory, storage::active_revision).await?;
    let revision_changed = active_revision != revision;
    if revision_changed {
        return Ok(false);
    }

    net::publish(mesh, local.bytes.clone()).await?;
    mark_announced(directory, pending, local.bytes).await?;
    Ok(true)
}

pub(super) async fn check_selected(
    tracker: &mut PublicationTracker,
    directory: &Path,
    member: &Member,
    mesh: &Mesh,
    report: impl Fn(String),
) -> Result<Option<Hash>> {
    let Some(hash) = net::selected_hash(mesh).await? else {
        return Ok(None);
    };
    let revision = storage::with_lock(directory, storage::active_revision).await?;

    if let Some((previous, base, accepted)) = &tracker.checked
        && *previous == hash
        && *base == revision
    {
        return Ok(accepted.then_some(hash));
    }

    let Some(bytes) = net::content(mesh, hash).await else {
        recover_missing_blob(tracker, mesh, hash, report);
        return Ok(None);
    };

    let accepted = accept_publication(directory, member, &bytes, report).await?;
    tracker.checked = Some((hash, revision, accepted));
    Ok(accepted.then_some(hash))
}

// support
fn recover_missing_blob(
    tracker: &mut PublicationTracker,
    mesh: &Mesh,
    hash: Hash,
    report: impl Fn(String),
) {
    while let Some(result) = tracker.recovery.try_join_next() {
        if let Ok(Err(error)) = result {
            report(format!("blob recovery: {error}"));
        }
    }

    if tracker.downloading != Some(hash) {
        tracker.recovery.abort_all();
    }

    let can_start_download = tracker.recovery.is_empty() && !mesh.peers.is_empty();
    if can_start_download {
        tracker.downloading = Some(hash);
        tracker.recovery.spawn(net::recover(mesh, hash));
    }
}

async fn mark_announced(
    directory: &Path,
    receipt: Option<BroadcastReceipt>,
    bytes: Vec<u8>,
) -> Result<()> {
    if let Some(receipt) = receipt {
        storage::with_lock(directory, move |replica| {
            storage::mark_announced(replica, receipt, &bytes)
        })
        .await?;
    }

    Ok(())
}

async fn read_or_restore_selected_blob(
    mesh: &Mesh,
    hash: Hash,
    directory: &Path,
    accepted_bytes: &[u8],
) -> Result<Option<Vec<u8>>> {
    if let Some(bytes) = net::content(mesh, hash).await {
        return Ok(Some(bytes));
    }

    let is_accepted_blob = Hash::new(accepted_bytes) == hash;
    if is_accepted_blob {
        net::restore_content(mesh, accepted_bytes).await?;
        return Ok(Some(accepted_bytes.to_vec()));
    }

    let publication_base =
        storage::with_lock(directory, |replica| Ok(storage::publication_base(replica)?)).await?;

    let Some(base) = publication_base else {
        return Ok(None);
    };

    if Hash::new(&base) != hash {
        return Ok(None);
    }

    net::restore_content(mesh, &base).await?;
    Ok(Some(base))
}
