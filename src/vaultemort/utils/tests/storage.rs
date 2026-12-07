use crate::{
    test_support::{publish, publish_pending, root},
    utils::{identity, storage},
};
use std::{fs, path::PathBuf};

#[tokio::test]
async fn names_the_active_snapshot_and_only_marks_unannounced_local_publications_pending() {
    let dir = tempfile::tempdir().unwrap();
    let state = root(dir.path());

    let replica = storage::lock(&state.directory).unwrap();
    assert_eq!(storage::active_revision(&replica).unwrap(), None);
    drop(replica);

    publish_pending(&state, vec![]).await;

    let replica = storage::lock(&state.directory).unwrap();
    let local = storage::active_revision(&replica).unwrap().unwrap();
    let pending = storage::pending_revision(&replica).unwrap().unwrap();
    assert!(pending.starts_with("local-"));
    assert_eq!(local.file_name().unwrap().to_str(), Some(pending.as_str()));

    storage::write_private(&replica, "announced", pending.as_bytes()).unwrap();
    assert_eq!(storage::pending_revision(&replica).unwrap(), None);

    let active = dir.path().join("vaultemort.json");
    let bytes = fs::read(&active).unwrap();
    fs::remove_file(&active).unwrap();
    fs::write(&active, &bytes).unwrap();
    fs::remove_file(dir.path().join(".vaultemort/announced")).unwrap();

    assert_eq!(
        storage::active_revision(&replica).unwrap(),
        Some(PathBuf::from(blake3::hash(&bytes).to_hex().to_string()))
    );
    assert_eq!(storage::pending_revision(&replica).unwrap(), None);
}

#[test]
fn checking_for_pending_publications_does_not_open_a_non_link() {
    let dir = tempfile::tempdir().unwrap();
    let state = root(dir.path());
    let replica = storage::lock(&state.directory).unwrap();
    fs::create_dir(dir.path().join("vaultemort.json")).unwrap();

    assert_eq!(storage::pending_revision(&replica).unwrap(), None);
    assert!(storage::active_revision(&replica).is_err());
}

#[test]
fn reading_a_dangling_snapshot_fails_instead_of_treating_the_vault_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let state = root(dir.path());
    let member = identity::parse_token(state.token.as_deref()).unwrap();
    let replica = storage::lock(&state.directory).unwrap();
    assert!(storage::accepted(&replica, &member).unwrap().is_none());

    std::os::unix::fs::symlink(
        ".vaultemort/missing.json",
        dir.path().join("vaultemort.json"),
    )
    .unwrap();
    assert!(storage::accepted(&replica, &member).is_err());
}

#[test]
fn rejects_a_different_topic_after_a_replica_directory_is_bound() {
    let dir = tempfile::tempdir().unwrap();
    let replica = storage::lock(dir.path()).unwrap();
    let first = identity::generate_topic();
    let other = identity::generate_topic();

    assert!(storage::matches_topic(&replica, &first).unwrap());
    storage::bind(&replica, &first).unwrap();

    assert!(storage::matches_topic(&replica, &first).unwrap());
    assert!(!storage::matches_topic(&replica, &other).unwrap());
}

#[tokio::test]
async fn a_broadcast_finishing_after_the_next_commit_advances_its_recovery_base()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish(&state, vec![]).await;
    publish_pending(&state, vec![]).await;

    let delivered = fs::read(dir.path().join("vaultemort.json"))?;
    let receipt = {
        let replica = storage::lock(dir.path())?;
        let pending = storage::pending_revision(&replica)?.unwrap();
        storage::broadcast_receipt(&replica, pending)?
    };

    publish_pending(&state, vec![]).await;
    let replica = storage::lock(dir.path())?;
    storage::mark_announced(&replica, receipt, &delivered)?;

    assert_eq!(storage::publication_base(&replica)?, Some(delivered));
    assert!(storage::pending_revision(&replica)?.is_some());
    Ok(())
}
