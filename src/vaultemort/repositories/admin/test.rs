use super::*;
use crate::test_support::{publish, root};

#[test]
fn a_new_root_pins_itself_and_a_new_admin_inherits_the_root_and_topic() {
    let first = issue(None, Vec::new());
    assert!(identity::is_root(&first));
    assert_eq!(first.root, identity::id(&first));

    let second = issue(Some(&first), Vec::new());
    assert!(!identity::is_root(&second));
    assert_eq!(second.root, first.root);
    assert_eq!(identity::vault_id(&second), identity::vault_id(&first));
    assert_ne!(identity::id(&second), identity::id(&first));
}

#[test]
fn only_a_pinned_root_is_root_and_it_cannot_be_removed() {
    let first = issue(None, Vec::new());
    assert_eq!(require_root(&first), Ok(()));
    assert_eq!(
        require_removable(&first, identity::id(&first)),
        Err(Rejection::RootEnrollment)
    );

    let second = issue(Some(&first), Vec::new());
    assert_eq!(require_root(&second), Err(Rejection::Unauthorized));
    assert_eq!(require_removable(&second, identity::id(&second)), Ok(()));
}

#[tokio::test]
async fn a_root_enrolls_and_removes_admins_but_never_itself() -> Result<()> {
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

    let signer = identity::parse_token(state.token.as_deref())?;
    let root_id = identity::id(&signer);
    let mut vault = vault::open(&storage, signer).await?;

    let admin = issue(Some(&vault.member), Vec::new());
    let admin_id = identity::id(&admin);

    add(&mut vault, admin_id)?;
    assert!(list(&vault).contains(&admin_id.to_string()));

    remove(&mut vault, admin_id)?;
    assert!(!list(&vault).contains(&admin_id.to_string()));

    assert_eq!(remove(&mut vault, root_id), Err(Rejection::RootEnrollment));
    Ok(())
}

#[tokio::test]
async fn a_plain_admin_cannot_change_admins() -> Result<()> {
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

    let owner = identity::parse_token(state.token.as_deref())?;
    let admin = issue(Some(&owner), Vec::new());
    let admin_id = identity::id(&admin);
    let mut vault = vault::open(&storage, admin).await?;

    assert_eq!(add(&mut vault, admin_id), Err(Rejection::Unauthorized));
    Ok(())
}
