use super::*;

pub(super) async fn publish_newer_local_vault(
    storage: &Storage,
    member: &Member,
    mesh: &Mesh,
) -> Result<bool> {
    let reader = member.clone();
    let local =
        storage::with_lock(storage, move |replica| storage::accepted(replica, &reader)).await?;
    let Some(local) = local else {
        return Ok(false);
    };

    let revision = Hash::new(&local.bytes);
    let selected = net::selected_hash(mesh).await?;
    if let Some(hash) = selected {
        if hash == revision {
            if net::content(mesh, hash).await.is_none() {
                net::restore_content(mesh, &local.bytes).await?;
            }

            return Ok(false);
        }

        let Some(bytes) = net::content(mesh, hash).await else {
            return Ok(false);
        };

        if let Ok(peer) = vault_utils::verify(&bytes, &identity::vault_id(member), member.root)
            && peer.content != local.vault.content
            && !supersedes(member, &local.vault.content, &peer.content)
        {
            return Ok(false);
        }
    }

    if net::selected_hash(mesh).await? != selected {
        return Ok(false);
    }

    let current = storage::revision(storage).await?;
    if current != Some(revision) {
        return Ok(false);
    }

    net::publish(mesh, local.bytes).await?;
    Ok(true)
}

pub(super) async fn check_selected(
    tracker: &mut PublicationTracker,
    storage: &Storage,
    member: &Member,
    mesh: &Mesh,
    report: impl Fn(String),
) -> Result<Option<Hash>> {
    let Some(hash) = net::selected_hash(mesh).await? else {
        return Ok(None);
    };

    let revision = storage::revision(storage).await?;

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

    let accepted = accept_publication(storage, member, &bytes, report).await?;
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
