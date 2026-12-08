use super::*;

pub(crate) fn get(token: Option<&str>) -> Result<Member, Rejection> {
    identity::parse_token(token).map_err(|_| Rejection::InvalidToken)
}

pub(crate) fn issue(requester: &Member, peers: Vec<EndpointId>) -> Member {
    let peers = if peers.is_empty() {
        requester.peers.clone()
    } else {
        peers
    };
    identity::issue_for(requester.root, requester.topic.clone(), peers)
}

pub(crate) fn list(vault: &Vault) -> Vec<(String, String)> {
    let mut grants = vault.content.access.clone();
    grants
        .entry("/".into())
        .or_default()
        .extend(vault.content.admins.iter().copied());

    let mut members = Vec::new();
    for (prefix, ids) in grants {
        for id in ids {
            members.push((prefix.clone(), id.to_string()));
        }
    }

    members
}

pub(crate) fn add(vault: &mut Vault, prefix: String, id: EndpointId) {
    vault.content.access.entry(prefix).or_default().insert(id);
}

pub(crate) fn remove(vault: &mut Vault, prefix: &str, id: EndpointId) {
    let Some(ids) = vault.content.access.get_mut(prefix) else {
        return;
    };

    ids.remove(&id);

    if ids.is_empty() {
        vault.content.access.remove(prefix);
    }
}
