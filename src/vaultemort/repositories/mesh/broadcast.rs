use super::sync::publish_newer_local_vault;
use super::*;

pub(crate) async fn broadcast(
    directory: &Path,
    network: &NetworkConfig,
    member: &Member,
    receipt: BroadcastReceipt,
) -> Result<()> {
    let started = time::Instant::now();
    let receipt = Arc::new(receipt);

    loop {
        let requested = receipt.clone();
        let delivery = storage::with_lock(directory, move |replica| {
            let already_announced = storage::is_delivered(&requested)?
                || storage::read_private(replica, "announced")?.as_ref()
                    == Some(&requested.revision);
            if already_announced {
                return Ok(Delivery::Announced);
            }

            let Some(lease) = storage::try_lease(replica, "mesh.lock")? else {
                return Ok(Delivery::InSession);
            };

            ensure!(
                storage::local_revision(replica)?.as_ref() == Some(&requested.revision),
                "committed revision was superseded before broadcast"
            );

            Ok(Delivery::Open(
                lease,
                storage::private_path(replica).to_owned(),
            ))
        })
        .await?;

        match delivery {
            Delivery::Announced => return Ok(()),
            Delivery::InSession => {
                ensure!(
                    started.elapsed() < network.check_timeout,
                    "active mesh session did not broadcast the committed revision before the deadline"
                );
                time::sleep(Duration::from_millis(100)).await;
            }
            Delivery::Open(_session, private_dir) => {
                let mut mesh = net::open(
                    &private_dir,
                    member.secret_key.clone(),
                    &member.topic,
                    network,
                )
                .await?;

                let result = async {
                    let bootstrap = net::bootstrap_peers(network, member.root, &member.peers);
                    net::load_peers(directory, &mut mesh, &bootstrap).await?;
                    // Start peer sync from the committed entry, not the previous document head.
                    publish_newer_local_vault(directory, member, &mesh).await?;

                    ensure!(
                        storage::is_delivered(&receipt)?,
                        "mesh could not announce the committed revision"
                    );

                    net::serve_announcement(&mut mesh, network).await;
                    Ok(())
                }
                .await;

                let _ = net::close(mesh).await;
                return result;
            }
        }
    }
}
