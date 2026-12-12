use super::*;

pub async fn generate_member_id_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let member = member::issue(&params.requester, params.peers);
    if let Some(mut registration) = params.registration {
        member::add(
            &mut registration.vault,
            registration.prefix,
            identity::id(&member),
        );
        vault::commit(registration.vault, &registration.network, None)
            .await
            .map_err(|error| with_committed_member(error, &member))?;
    }

    Ok(member)
}

// support
fn with_committed_member(error: Error, member: &Member) -> Error {
    if let Some(PublishError::Broadcast { .. }) = error.downcast_ref() {
        return RegistrationFailure {
            member: member.clone(),
            error,
        }
        .into();
    }
    error
}
