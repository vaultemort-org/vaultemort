use super::*;

mod when_document_sync_fails {
    use super::*;

    mod when_the_peer_confirms_another_hash {
        use super::*;

        #[tokio::test]
        async fn it_fails_at_the_check_deadline() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let owner = root(&dir.path().join("owner"));
            publish(&owner, vec![]).await;
            let peer = confirmation_peer(&owner).await?;
            peer.accepted.send_replace(Some(Hash::new(b"other")));
            let agent =
                open_agent(&peer.storage, &peer.member, Schedule::Once, peer.network).await?;

            let result = sync_once(&peer.storage, &agent, &CancellationToken::new(), &|_| {}).await;

            let error = result.unwrap_err();
            assert!(error.to_string().contains("check deadline"));
            peer.router.shutdown().await?;
            Ok(())
        }
    }

    mod when_the_peer_confirms_the_local_hash {
        use super::*;

        #[tokio::test]
        async fn it_finishes_verification_before_advertising_the_revision() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let owner = root(dir.path());
            let publication = publish(&owner, vec![]).await;
            let peer = confirmation_peer(&owner).await?;
            peer.accepted.send_replace(Some(publication.hash));
            let agent =
                open_agent(&peer.storage, &peer.member, Schedule::Once, peer.network).await?;
            let mut mesh = net::open(
                peer.member.secret_key.clone(),
                &peer.member.topic,
                &agent.network,
            )
            .await?;
            let mut advertised = mesh.accepted.subscribe();
            let (verified, _) = watch::channel(false);

            // The publisher is free to disconnect on the first advertised hash.
            tokio::select! {
                biased;
                _ = advertised.changed() => panic!("advertised while still waiting for the peer"),
                result = time::timeout(
                    agent.network.check_timeout,
                    agent::watch_document(&peer.storage, &agent, &mut mesh, &verified, &|_| {}),
                ) => result??,
            }

            assert!(*verified.borrow());
            assert_eq!(*advertised.borrow(), Some(publication.hash));
            peer.router.shutdown().await?;
            net::close(mesh).await
        }

        #[tokio::test]
        async fn it_reports_the_peer_as_synced_and_verified() -> anyhow::Result<()> {
            let dir = tempfile::tempdir()?;
            let owner = root(&dir.path().join("owner"));
            let publication = publish(&owner, vec![]).await;
            let peer = confirmation_peer(&owner).await?;
            peer.accepted.send_replace(Some(publication.hash));
            let agent =
                open_agent(&peer.storage, &peer.member, Schedule::Once, peer.network).await?;
            let (tx, mut events) = mpsc::unbounded_channel();

            sync_once(&peer.storage, &agent, &CancellationToken::new(), &|event| {
                tx.send(event).unwrap();
            })
            .await?;

            let events: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
            assert!(events.iter().any(|event| matches!(event, AgentEvent::Retry(reason) if reason.contains("unable to synchronize"))));
            assert!(
                matches!(events.as_slice(), [.., AgentEvent::Synced(id), AgentEvent::Verified] if *id == peer.router.endpoint().id())
            );
            peer.router.shutdown().await?;
            Ok(())
        }
    }
}

// support
struct ConfirmationPeer {
    storage: Storage,
    member: Member,
    router: iroh::protocol::Router,
    accepted: watch::Sender<Option<Hash>>,
    network: NetworkConfig,
}

async fn confirmation_peer(owner: &TestVault) -> anyhow::Result<ConfirmationPeer> {
    let storage = Storage::file(&owner.vault_file);
    let member = identity::parse_token(owner.token.as_deref())?;
    let mut network = owner.network.clone();

    let (router, accepted) = net::confirmation_only_peer(&member.topic, &network).await?;
    network.peers = vec![router.endpoint().addr()];
    network.check_timeout = Duration::from_secs(3);

    Ok(ConfirmationPeer {
        storage,
        member,
        router,
        accepted,
        network,
    })
}
