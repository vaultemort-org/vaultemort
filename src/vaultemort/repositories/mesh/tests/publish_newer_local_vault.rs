use super::*;

mod when_the_encoding_differs {
    use super::*;

    #[tokio::test]
    async fn it_adopts_the_selected_bytes_without_republishing() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        publish(&root, vec![]).await;
        let local = fs::read(&root.vault_file)?;
        let signed: crate::SignedVault = serde_json::from_slice(&local)?;
        let different_encoding = serde_json::to_vec_pretty(&signed)?;
        let mesh = open_mesh(&member.topic).await?;
        let selected = Hash::new(&different_encoding);
        net::publish(
            &mesh,
            signed.content.admins_version,
            signed.content.version,
            different_encoding.clone(),
        )
        .await?;
        let mut tracker = PublicationTracker::default();

        let published = publish_newer_local_vault(&storage, &member, &mesh).await?;
        let accepted = check_selected(&mut tracker, &storage, &member, &mesh, |_| {}).await?;
        let published_again = publish_newer_local_vault(&storage, &member, &mesh).await?;

        assert_ne!(selected, Hash::new(&local));
        assert!(!published);
        assert_eq!(accepted, Some(selected));
        assert_eq!(fs::read(&root.vault_file)?, different_encoding);
        assert!(!published_again);
        assert_eq!(net::selected(&mesh).map(|entry| entry.hash), Some(selected));
        net::close(mesh).await
    }
}

mod when_the_document_is_empty {
    use super::*;

    #[tokio::test]
    async fn it_restores_the_accepted_revision() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        publish(&root, vec![]).await;
        let local = fs::read(&root.vault_file)?;
        let mesh = open_mesh(&member.topic).await?;

        let published = publish_newer_local_vault(&storage, &member, &mesh).await?;

        assert!(published);
        assert_eq!(
            net::selected(&mesh).map(|entry| entry.hash),
            Some(Hash::new(&local))
        );
        net::close(mesh).await
    }
}

mod when_several_edits_were_made_offline {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_publishes_only_the_latest() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        publish(&root, vec![]).await;
        publish(&root, vec![Operation::Set("/KEY".into(), "old".into())]).await;
        publish(&root, vec![Operation::Set("/KEY".into(), "new".into())]).await;
        let local = fs::read(&root.vault_file)?;
        let mesh = open_mesh(&member.topic).await?;

        let published = publish_newer_local_vault(&storage, &member, &mesh).await?;

        assert!(published);
        let selected = net::selected(&mesh)
            .map(|entry| entry.hash)
            .expect("the new publication");
        assert_eq!(net::content(&mesh, selected).await, Some(local));
        net::close(mesh).await
    }
}

mod when_the_peer_selected_newer_admins {
    use super::*;

    mod when_the_selected_blob_is_unavailable {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn it_does_not_publish_over_the_selection() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let scenario = newer_admins_selection(dir.path()).await?;

            let published =
                publish_newer_local_vault(&scenario.storage, &scenario.member, &scenario.mesh)
                    .await?;

            assert!(!published);
            assert_eq!(
                net::selected(&scenario.mesh).map(|entry| entry.hash),
                Some(scenario.selected)
            );
            net::close(scenario.mesh).await
        }
    }

    mod when_the_selected_blob_is_available {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn it_does_not_publish_over_the_selection() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let scenario = newer_admins_selection(dir.path()).await?;
            net::restore_content(&scenario.mesh, &scenario.selected_bytes).await?;

            let published =
                publish_newer_local_vault(&scenario.storage, &scenario.member, &scenario.mesh)
                    .await?;

            assert!(!published);
            assert_eq!(
                net::selected(&scenario.mesh).map(|entry| entry.hash),
                Some(scenario.selected)
            );
            net::close(scenario.mesh).await
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn it_lets_the_selection_replace_unpublished_local_edits() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let scenario = newer_admins_selection(dir.path()).await?;
            net::restore_content(&scenario.mesh, &scenario.selected_bytes).await?;
            publish_newer_local_vault(&scenario.storage, &scenario.member, &scenario.mesh).await?;
            let mut tracker = PublicationTracker::default();

            let accepted = check_selected(
                &mut tracker,
                &scenario.storage,
                &scenario.member,
                &scenario.mesh,
                |_| {},
            )
            .await?;

            assert_eq!(accepted, Some(scenario.selected));
            assert_eq!(fs::read(&scenario.local_file)?, scenario.selected_bytes);
            net::close(scenario.mesh).await
        }
    }
}

mod when_the_selected_blob_is_missing_locally {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_restores_the_blob_without_republishing_the_entry() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        publish(&root, vec![]).await;
        let local = fs::read(&root.vault_file)?;
        let mesh = open_mesh(&member.topic).await?;
        let selected = select_without_content(&mesh, &local);

        let published = publish_newer_local_vault(&storage, &member, &mesh).await?;

        assert!(!published);
        assert_eq!(net::content(&mesh, selected).await, Some(local));
        net::close(mesh).await
    }
}

mod when_the_peer_is_behind {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_republishes_the_newer_vault() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        let older_publication = publish(&root, vec![]).await;
        let older = fs::read(&root.vault_file)?;
        publish(&root, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
        let newer = fs::read(&root.vault_file)?;
        let mesh = open_mesh(&member.topic).await?;
        net::publish(
            &mesh,
            older_publication.admins_version,
            older_publication.version,
            older,
        )
        .await?;

        let published = publish_newer_local_vault(&storage, &member, &mesh).await?;

        assert!(published);
        let selected = net::selected(&mesh)
            .map(|entry| entry.hash)
            .expect("the republished vault");
        assert_eq!(net::content(&mesh, selected).await, Some(newer));
        net::close(mesh).await
    }
}

mod when_a_candidate_claims_a_higher_version_for_an_older_vault {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_rejects_the_candidate_and_preserves_the_verified_selection() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = root(dir.path());
        let storage = Storage::file(&root.vault_file);
        let member = identity::parse_token(root.token.as_deref())?;
        publish(&root, vec![]).await;
        let older = fs::read(&root.vault_file)?;
        let newer_publication =
            publish(&root, vec![Operation::Set("/KEY".into(), "newer".into())]).await;
        let newer = fs::read(&root.vault_file)?;

        let mesh = open_mesh(&member.topic).await?;
        net::publish(
            &mesh,
            newer_publication.admins_version,
            newer_publication.version,
            newer,
        )
        .await?;

        net::restore_content(&mesh, &older).await?;
        net::offer_candidate(
            &mesh,
            newer_publication.admins_version + 1,
            newer_publication.version + 1,
            Hash::new(&older),
        );

        let mut tracker = PublicationTracker::default();
        let accepted = check_selected(&mut tracker, &storage, &member, &mesh, |_| {}).await?;

        assert_eq!(accepted, None);
        assert_eq!(
            net::selected(&mesh).map(|entry| entry.hash),
            Some(newer_publication.hash)
        );
        net::close(mesh).await
    }
}

// support
struct NewerAdminsSelection {
    storage: Storage,
    member: Member,
    mesh: Mesh,
    local_file: std::path::PathBuf,
    selected: Hash,
    selected_bytes: Vec<u8>,
}

// A peer enrolls another admin while this replica commits unpublished edits on the old base.
async fn newer_admins_selection(dir: &std::path::Path) -> anyhow::Result<NewerAdminsSelection> {
    let local = root(&dir.join("local"));
    let storage = Storage::file(&local.vault_file);
    let member = identity::parse_token(local.token.as_deref())?;
    publish(&local, vec![]).await;

    let peer = TestVault {
        vault_file: dir.join("peer").join("vaultemort.json"),
        ..local.clone()
    };
    let base = fs::read(&local.vault_file)?;
    accept_publication(&Storage::file(&peer.vault_file), &member, &base, |_| {}).await?;
    let extra_admin = new_signer(&peer).id;
    enroll(&peer, &extra_admin).await;
    let selected_bytes = fs::read(&peer.vault_file)?;

    let mesh = open_mesh(&member.topic).await?;
    let selected = select_without_content(&mesh, &selected_bytes);

    publish(&local, vec![]).await;
    publish(&local, vec![Operation::Set("/KEY".into(), "new".into())]).await;

    Ok(NewerAdminsSelection {
        storage,
        member,
        mesh,
        local_file: local.vault_file,
        selected,
        selected_bytes,
    })
}

async fn open_mesh(topic: &MeshTopic) -> anyhow::Result<Mesh> {
    let config = NetworkConfig {
        mdns: false,
        dns: false,
        relay: RelayMode::Disabled,
        bind: vec!["127.0.0.1:0".parse()?],
        ..NetworkConfig::default()
    };

    let mesh = net::open(SecretKey::generate(), topic, &config).await?;
    Ok(mesh)
}

fn select_without_content(mesh: &Mesh, bytes: &[u8]) -> Hash {
    let signed: crate::SignedVault = serde_json::from_slice(bytes).unwrap();
    let hash = Hash::new(bytes);
    net::advertise(
        mesh,
        signed.content.admins_version,
        signed.content.version,
        hash,
    );
    hash
}
