use super::*;

pub(crate) async fn broadcast(
    storage: &Storage,
    network: &NetworkConfig,
    member: &Member,
) -> Result<()> {
    let lease = storage::with_lock(storage, |replica| {
        let Some(_agent) = storage::try_lease(replica, LeaseKind::Agent)? else {
            return Ok(None);
        };

        storage::try_lease(replica, LeaseKind::Broadcast)
    })
    .await?;

    // A running agent observes the replacement on its next check.
    let Some(_lease) = lease else {
        return Ok(());
    };

    let mut mesh = net::open(member.secret_key.clone(), &member.topic, network).await?;
    let result = async {
        let bootstrap = net::bootstrap_peers(network, member.root, &member.peers);
        net::load_peers(&mut mesh, &bootstrap).await;
        publish_newer_local_vault(storage, member, &mesh).await?;
        net::serve_announcement(&mut mesh, network).await;
        Ok(())
    }
    .await;

    let _ = net::close(mesh).await;
    result
}
