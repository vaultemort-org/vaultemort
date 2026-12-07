use super::*;

pub(crate) fn issue(requester: Option<&Member>) -> Member {
    match requester {
        Some(requester) => identity::issue_for(requester.root, requester.topic.clone()),
        None => identity::issue_root(),
    }
}

pub(crate) fn require_root(member: &Member) -> Result<(), Rejection> {
    if !identity::is_root(member) {
        return Err(Rejection::Unauthorized);
    }

    Ok(())
}

pub(crate) fn require_removable(member: &Member, id: EndpointId) -> Result<(), Rejection> {
    if member.root == id {
        return Err(Rejection::RootEnrollment);
    }

    Ok(())
}

pub(crate) fn list(vault: &Vault) -> Vec<String> {
    vault
        .content
        .admins
        .iter()
        .map(ToString::to_string)
        .collect()
}

pub(crate) fn add(vault: &mut Vault, id: EndpointId) -> Result<(), Rejection> {
    require_root(&vault.member)?;

    vault.content.admins.insert(id);
    Ok(())
}

pub(crate) fn remove(vault: &mut Vault, id: EndpointId) -> Result<(), Rejection> {
    require_root(&vault.member)?;
    require_removable(&vault.member, id)?;

    vault.content.admins.remove(&id);
    Ok(())
}
