use super::*;
use crate::test_support::{publish, root};

#[tokio::test]
async fn reads_staged_writes_before_committed_values_and_forgets_deleted_ones() -> Result<()> {
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(
        &state,
        vec![Operation::Set("/KEY".into(), "committed".into())],
    )
    .await;

    let signer = member::get(state.token.as_deref())?;
    let mut vault = vault::open(&storage, signer).await?;
    assert_eq!(read(get(&vault, "/KEY")?)?, b"committed");

    set(&mut vault, "/KEY".into(), b"staged".to_vec());
    assert_eq!(read(get(&vault, "/KEY")?)?, b"staged");

    delete(&mut vault, "/KEY");
    let error = get(&vault, "/KEY")
        .err()
        .expect("a deleted secret is unreadable");
    assert_eq!(error.downcast::<Rejection>()?, Rejection::UnreadableSecret);
    Ok(())
}

#[tokio::test]
async fn a_member_without_a_grant_cannot_read_a_secret() -> Result<()> {
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

    let owner = identity::parse_token(state.token.as_deref())?;
    let outsider = identity::issue_for(owner.root, owner.topic, Vec::new());
    let vault = vault::open(&storage, outsider).await?;

    let error = get(&vault, "/KEY")
        .err()
        .expect("an ungranted secret is unreadable");
    assert_eq!(error.downcast::<Rejection>()?, Rejection::UnreadableSecret);
    Ok(())
}

#[tokio::test]
async fn exposes_only_secrets_under_the_selected_path_and_skips_an_unchanged_revision() -> Result<()>
{
    let dir = tempdir()?;
    let state = root(dir.path());
    let storage = Storage::file(&state.vault_file);
    publish(
        &state,
        vec![
            Operation::Set("/app/KEY".into(), "app".into()),
            Operation::Set("/other/KEY".into(), "other".into()),
        ],
    )
    .await;

    let member = identity::parse_token(state.token.as_deref())?;
    let change = changed_environment(&storage, &member, "/app/", None).await?;
    let Some((revision, environment)) = change else {
        panic!("expected the published environment")
    };
    assert_eq!(
        environment,
        Environment::from([("KEY".into(), "app".into())])
    );

    let unchanged = changed_environment(&storage, &member, "/app/", Some(revision)).await?;
    assert!(unchanged.is_none());
    Ok(())
}
