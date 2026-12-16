use super::*;

pub(super) async fn publish_newer_local_vault(
    storage: &Storage,
    member: &Member,
    mesh: &Mesh,
) -> Result<bool> {
    let local = read_accepted(storage, member).await?;
    let Some(local) = local else {
        return Ok(false);
    };

    let revision = Hash::new(&local.bytes);
    let local_version = vault_utils::order(&local.vault.content);
    let selected = net::selected(mesh);

    if let Some(entry) = selected {
        if entry.hash == revision {
            if net::content(mesh, entry.hash).await.is_none() {
                net::restore_content(mesh, &local.bytes).await?;
            }

            net::confirm_selection(
                mesh,
                Selection {
                    admins_version: local.vault.content.admins_version,
                    version: local.vault.content.version,
                    hash: revision,
                },
            );
            return Ok(false);
        }

        if let Some(bytes) = net::content(mesh, entry.hash).await {
            if let Ok(peer) = vault_utils::verify(&bytes, &identity::vault_id(member), member.root)
                && !supersedes(member, &local.vault.content, &peer.content)
            {
                return Ok(false);
            }
        } else if (entry.admins_version, entry.version) >= local_version {
            return Ok(false);
        }
    }

    if net::selected(mesh) != selected {
        return Ok(false);
    }

    let current = storage::revision(storage).await?;
    if current != Some(revision) {
        return Ok(false);
    }

    net::publish(
        mesh,
        local.vault.content.admins_version,
        local.vault.content.version,
        local.bytes,
    )
    .await?;
    Ok(true)
}

pub(super) async fn check_selected(
    tracker: &mut PublicationTracker,
    storage: &Storage,
    member: &Member,
    mesh: &Mesh,
    report: impl Fn(String),
) -> Result<Option<Hash>> {
    let Some(selected) = net::selected(mesh) else {
        return Ok(None);
    };
    let hash = selected.hash;

    let revision = storage::revision(storage).await?;

    if let Some((previous, base, accepted)) = &tracker.checked
        && *previous == hash
        && *base == revision
    {
        if !accepted {
            net::reject_candidate(mesh, hash);
        }

        return Ok(accepted.then_some(hash));
    }

    let Some(bytes) = net::content(mesh, hash).await else {
        recover_missing_blob(tracker, mesh, hash);
        return Ok(None);
    };

    match accept_publication(storage, member, &bytes, report).await? {
        Acceptance::Accepted(version) => {
            net::confirm_selection(
                mesh,
                Selection {
                    admins_version: version.admins_version,
                    version: version.version,
                    hash,
                },
            );
            tracker.checked = Some((hash, revision, true));
            Ok(Some(hash))
        }
        Acceptance::Stale => Ok(None),
        Acceptance::Rejected => {
            net::reject_candidate(mesh, hash);
            tracker.checked = Some((hash, revision, false));
            Ok(None)
        }
    }
}

// support
fn recover_missing_blob(tracker: &mut PublicationTracker, mesh: &Mesh, hash: Hash) {
    if tracker.downloading != Some(hash) {
        tracker.recovery.abort_all();
    }

    let can_start_download = tracker.recovery.is_empty() && !mesh.peers.is_empty();
    if can_start_download {
        tracker.downloading = Some(hash);
        tracker.recovery.spawn(net::recover(mesh, hash));
    }
}
