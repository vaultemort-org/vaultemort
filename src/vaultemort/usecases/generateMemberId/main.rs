use super::*;

pub async fn generate_member_id_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let mut peers = Vec::new();
    for peer in &params.sync.network.peers {
        peers.push(peer.id);
    }

    let member = member::issue(&params.requester, peers);

    if let Some(mut registration) = params.registration {
        member::add(
            &mut registration.vault,
            registration.path,
            identity::id(&member),
        );

        vault::commit(registration.vault, &params.sync, registration.confirm)
            .await
            .map_err(|error| with_committed_member(error, &member))?;
    }

    Ok(member)
}

// support
fn with_committed_member(error: Error, member: &Member) -> Error {
    if let Some(PublishError::Broadcast { .. } | PublishError::Unconfirmed { .. }) =
        error.downcast_ref()
    {
        return RegistrationFailure {
            member: member.clone(),
            error,
        }
        .into();
    }

    error
}
