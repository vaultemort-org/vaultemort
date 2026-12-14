use crate::{
    Storage,
    test_support::{publish, root},
    utils::{identity, storage},
};
use std::fs;

mod revision {
    use super::*;

    mod when_publishing_to_a_file {
        use super::*;

        #[tokio::test]
        async fn it_needs_only_the_json_and_an_empty_lock() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let state = root(dir.path());
            let storage = Storage::file(&state.vault_file);

            let published = publish(&state, vec![]).await;
            let revision = storage::revision(&storage).await?;

            assert_eq!(revision, Some(published.hash));
            assert!(fs::symlink_metadata(&state.vault_file)?.is_file());
            assert_eq!(
                fs::metadata(dir.path().join("vaultemort.json.lock"))?.len(),
                0
            );
            assert_eq!(fs::read_dir(dir.path())?.count(), 2);
            Ok(())
        }
    }
}

mod try_lease {
    use super::*;

    mod when_an_agent_owns_the_replica {
        use super::*;

        #[tokio::test]
        async fn it_excludes_other_agents_without_blocking_transactions() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let lease = storage::with_lock(&storage, |replica| {
                    storage::try_lease(replica, storage::LeaseKind::Agent)
                })
                .await?
                .unwrap();

                let other = storage::with_lock(&storage.clone(), |replica| {
                    storage::try_lease(replica, storage::LeaseKind::Agent)
                })
                .await?;
                assert!(other.is_none());
                drop(lease);
                assert!(
                    storage::with_lock(&storage, |replica| storage::try_lease(
                        replica,
                        storage::LeaseKind::Agent
                    ))
                    .await?
                    .is_some()
                );
            }

            Ok(())
        }
    }
}

mod with_lock {
    use super::*;

    mod when_copying_only_the_json {
        use super::*;

        #[tokio::test]
        async fn it_preserves_the_signature_and_topic_binding() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let state = root(dir.path());
            let member = identity::parse_token(state.token.as_deref())?;
            let published = publish(&state, vec![]).await;
            let copy = dir.path().join("renamed.json");
            fs::copy(&state.vault_file, &copy)?;

            storage::with_lock(&Storage::file(&copy), move |replica| {
                assert!(storage::matches_topic(replica, &member.topic)?);
                assert!(!storage::matches_topic(
                    replica,
                    &identity::generate_topic()
                )?);
                assert!(storage::accepted(replica, &member)?.is_some());
                assert_eq!(storage::active_revision(replica), Some(published.hash));
                Ok(())
            })
            .await
        }
    }

    mod when_the_path_is_a_dangling_link {
        use super::*;

        #[tokio::test]
        async fn it_rejects_the_link() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("vault.json");
            std::os::unix::fs::symlink("missing.json", &path)?;

            let result = storage::with_lock(&Storage::file(path), |_| Ok(())).await;

            assert!(result.is_err());
            Ok(())
        }
    }

    mod when_the_path_ends_in_a_directory {
        use super::*;

        #[tokio::test]
        async fn it_rejects_the_path_before_creating_state() {
            let dir = tempfile::tempdir().unwrap();
            let storage = Storage::file(dir.path().join("work.json/."));

            let result = storage::with_lock(&storage, |_| Ok(())).await;

            assert!(result.is_err());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

    mod when_the_path_is_a_symlink {
        use super::*;

        #[tokio::test]
        async fn it_preserves_the_link_and_target() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let owner = root(dir.path());
            publish(&owner, vec![]).await;
            let before = fs::read(&owner.vault_file)?;
            let alias = dir.path().join("alias.json");
            std::os::unix::fs::symlink(&owner.vault_file, &alias)?;

            let result = storage::with_lock(&Storage::file(&alias), |replica| {
                storage::activate(replica, b"replacement".to_vec())
            })
            .await;

            assert!(result.is_err());
            assert!(alias.is_symlink());
            assert_eq!(fs::read(&owner.vault_file)?, before);
            Ok(())
        }
    }
}
