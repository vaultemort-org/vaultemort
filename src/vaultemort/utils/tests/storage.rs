use crate::{
    Storage,
    test_support::{publish, root},
    utils::{
        error::StorageError,
        storage::{self, Role},
    },
};
use std::fs;

mod read {
    use super::*;

    mod when_publishing_to_a_file {
        use super::*;

        #[tokio::test]
        async fn it_needs_only_the_json_and_an_empty_lock() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let state = root(dir.path());
            let storage = Storage::file(&state.vault_file);
            let published = publish(&state, vec![]).await;

            let snapshot = storage::read(&storage).await?;

            assert_eq!(snapshot.revision, Some(published.hash));
            assert!(fs::symlink_metadata(&state.vault_file)?.is_file());
            assert_eq!(
                fs::metadata(dir.path().join("vaultemort.json.lock"))?.len(),
                0
            );
            assert_eq!(fs::read_dir(dir.path())?.count(), 2);
            Ok(())
        }
    }

    mod when_copying_only_the_json {
        use super::*;

        #[tokio::test]
        async fn it_reads_the_same_bytes_and_revision() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let state = root(dir.path());
            let published = publish(&state, vec![]).await;
            let copy = dir.path().join("renamed.json");
            fs::copy(&state.vault_file, &copy)?;

            let snapshot = storage::read(&Storage::file(&copy)).await?;

            assert_eq!(snapshot.bytes, Some(fs::read(&state.vault_file)?));
            assert_eq!(snapshot.revision, Some(published.hash));
            Ok(())
        }
    }

    mod when_the_path_is_a_dangling_link {
        use super::*;

        #[tokio::test]
        async fn it_rejects_the_link_before_creating_a_lock() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("vault.json");
            std::os::unix::fs::symlink("missing.json", &path)?;

            let storage = Storage::file(path);
            let state = storage::has_state(&storage).await;
            let result = storage::read(&storage).await;

            assert!(state.is_err());
            assert!(result.is_err());
            assert!(!dir.path().join("vault.json.lock").exists());
            Ok(())
        }
    }

    mod when_the_path_ends_in_a_directory {
        use super::*;

        #[tokio::test]
        async fn it_rejects_the_path_before_creating_state() {
            let dir = tempfile::tempdir().unwrap();
            let storage = Storage::file(dir.path().join("work.json/."));

            let result = storage::read(&storage).await;

            assert!(result.is_err());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }
}

mod write {
    use super::*;

    mod when_nothing_changed_since_reading {
        use super::*;

        #[tokio::test]
        async fn it_replaces_the_vault() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let empty = storage::read(&storage).await?;
                storage::write(&storage, &empty, b"first".to_vec()).await?;
                let snapshot = storage::read(&storage).await?;

                storage::write(&storage, &snapshot, b"next".to_vec()).await?;

                let stored = storage::read(&storage).await?;
                assert_eq!(stored.bytes, Some(b"next".to_vec()));
            }

            Ok(())
        }
    }

    mod when_another_write_happened_since_reading {
        use super::*;

        #[tokio::test]
        async fn it_rejects_the_stale_snapshot() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let stale = storage::read(&storage).await?;
                let current = storage::read(&storage).await?;
                storage::write(&storage, &current, b"first".to_vec()).await?;

                let result = storage::write(&storage, &stale, b"second".to_vec()).await;

                let error = result.unwrap_err();
                assert!(matches!(error.downcast_ref(), Some(StorageError::Stale)));
                let stored = storage::read(&storage).await?;
                assert_eq!(stored.bytes, Some(b"first".to_vec()));
            }

            Ok(())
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
            let storage = Storage::file(&alias);
            let snapshot = storage::read(&Storage::file(&owner.vault_file)).await?;
            std::os::unix::fs::symlink(&owner.vault_file, &alias)?;

            let result = storage::write(&storage, &snapshot, b"replacement".to_vec()).await;

            assert!(result.is_err());
            assert!(alias.is_symlink());
            assert!(!dir.path().join("alias.json.lock").exists());
            assert_eq!(fs::read(&owner.vault_file)?, before);
            Ok(())
        }
    }
}

mod claim {
    use super::*;

    mod when_an_agent_is_running {
        use super::*;

        #[tokio::test]
        async fn it_refuses_a_second_agent_and_broadcasts() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let _agent = storage::claim(&storage, Role::Agent).await?.unwrap();

                let second_agent = storage::claim(&storage.clone(), Role::Agent).await?;
                let broadcast = storage::claim(&storage, Role::Broadcast).await?;

                assert!(second_agent.is_none());
                assert!(broadcast.is_none());
            }

            Ok(())
        }

        #[tokio::test]
        async fn it_does_not_block_reads_and_writes() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let _agent = storage::claim(&storage, Role::Agent).await?.unwrap();

                let snapshot = storage::read(&storage).await?;
                storage::write(&storage, &snapshot, b"next".to_vec()).await?;

                let stored = storage::read(&storage).await?;
                assert_eq!(stored.bytes, Some(b"next".to_vec()));
            }

            Ok(())
        }
    }

    mod when_the_agent_stops {
        use super::*;

        #[tokio::test]
        async fn it_lets_another_agent_start() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            for storage in [
                Storage::file(dir.path().join("vault.json")),
                Storage::memory(),
            ] {
                let first = storage::claim(&storage, Role::Agent).await?.unwrap();
                drop(first);

                let second = storage::claim(&storage, Role::Agent).await?;

                assert!(second.is_some());
            }

            Ok(())
        }
    }
}
