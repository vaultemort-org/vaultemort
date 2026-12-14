use super::*;

pub fn generate_admin_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params)?;

    let mut peers = Vec::new();
    for peer in params.network.peers {
        peers.push(peer.id);
    }

    let admin = admin::issue(params.requester.as_ref(), peers);
    Ok(admin)
}
