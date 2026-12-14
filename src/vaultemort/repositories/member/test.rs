use super::*;
use crate::test_support::{publish, root};

#[test]
fn a_member_requires_a_valid_token_and_inherits_the_requester_root_and_topic() {
    assert_eq!(get(Some("invalid")).err(), Some(Rejection::InvalidToken));

    let requester = admin::issue(None, Vec::new());
    let member = issue(&requester, Vec::new());

    assert_eq!(member.root, requester.root);
    assert_eq!(identity::vault_id(&member), identity::vault_id(&requester));
    assert_ne!(identity::id(&member), identity::id(&requester));
}

#[tokio::test]
async fn lists_admins_under_the_root_path_and_forgets_empty_grants() -> Result<()> {
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

    let signer = get(state.token.as_deref())?;
    let mut vault = vault::open(&storage, signer).await?;
    let root_id = identity::id(&vault.member).to_string();
    let reader = identity::id(&issue(&vault.member, Vec::new()));

    add(&mut vault, "/app/".into(), reader);
    assert_eq!(
        list(&vault),
        vec![
            ("/".into(), root_id.clone()),
            ("/app/".into(), reader.to_string())
        ]
    );

    remove(&mut vault, "/app/", reader);
    assert_eq!(list(&vault), vec![("/".into(), root_id)]);
    assert!(!vault.content.access.contains_key("/app/"));
    Ok(())
}
