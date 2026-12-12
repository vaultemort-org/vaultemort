use super::*;
use crate::test_support::{
    enroll, new_signer, publish as publish_ops, publish_pending, read, root,
};

#[tokio::test]
async fn concurrent_drafts_compare_their_original_revision_at_commit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish_ops(&state, vec![Operation::Set("/KEY".into(), "before".into())]).await;

    let reader = open(&state.directory, member::get(state.token.as_deref())?).await?;
    let mut first = open(&state.directory, member::get(state.token.as_deref())?).await?;
    let mut second = open(&state.directory, member::get(state.token.as_deref())?).await?;
    secret::set(&mut first, "/KEY".into(), b"first".to_vec());
    secret::set(&mut second, "/KEY".into(), b"second".to_vec());

    let (a, b) = tokio::try_join!(sign(first), sign(second))?;
    let results = tokio::join!(
        publish(a, &state.network, None),
        publish(b, &state.network, None)
    );
    let (winner, error) = match results {
        (Ok(_), Err(error)) => (b"first".as_slice(), error),
        (Err(error), Ok(_)) => (b"second".as_slice(), error),
        _ => panic!("exactly one draft should win"),
    };

    assert!(matches!(
        error.downcast::<PublishError>()?,
        PublishError::StaleDraft
    ));
    assert_eq!(secret::read(secret::get(&reader, "/KEY")?)?, b"before");
    assert_eq!(read(&state, "/KEY").await.unwrap(), winner);
    Ok(())
}

#[tokio::test]
async fn a_revoked_signer_cannot_commit_a_previously_sealed_draft() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish_ops(&state, vec![]).await;

    let enrolled = new_signer(&state);
    enroll(&state, &enrolled.id).await;
    let signer = || member::get(enrolled.state.token.as_deref());
    let sealed = sign(open(&state.directory, signer()?).await?).await?;

    let removal = remove_admin::RawParams {
        directory: state.directory.clone(),
        token: state.token.clone(),
        network: state.network.clone(),
        id: enrolled.id,
    };
    assert!(remove_admin::remove_admin_usecase(removal).await.is_ok());

    let file = dir.path().join("vaultemort.json");
    let revoked = fs::read(&file)?;
    let error = publish(sealed, &state.network, None)
        .await
        .err()
        .expect("a stale draft");
    assert!(matches!(
        error.downcast::<PublishError>()?,
        PublishError::StaleDraft
    ));

    let error = sign(open(&state.directory, signer()?).await?)
        .await
        .err()
        .expect("unauthorized signer");
    assert_eq!(error.downcast::<Rejection>()?, Rejection::Unauthorized);
    assert_eq!(fs::read(&file)?, revoked);
    Ok(())
}

#[tokio::test]
async fn failed_reencryption_leaves_the_accepted_revision_and_grants_untouched() -> Result<()> {
    use crate::utils::encryption;
    use std::collections::BTreeSet;

    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish_ops(
        &state,
        vec![Operation::Set("/KEY".into(), "original".into())],
    )
    .await;

    // Replace /KEY ciphertext with one encrypted only for another key, signed by root.
    let owner = identity::parse_token(state.token.as_deref())?;
    let outsider = member::issue(&owner, Vec::new());
    let file = dir.path().join("vaultemort.json");
    let mut signed: SignedVault = serde_json::from_slice(&fs::read(&file)?)?;
    let unreadable = encryption::encrypt(b"secret", &BTreeSet::from([identity::id(&outsider)]))?;
    signed.content.secrets.insert("/KEY".into(), unreadable);
    let payload = vault_utils::vault_payload(&signed.content)?;
    signed.vault_signature = identity::sign(&owner.secret_key, &payload);
    let bytes = serde_json::to_vec(&signed)?;
    let replica = storage::lock(&state.directory)?;
    storage::activate(&replica, &bytes, SnapshotOrigin::Local)?;
    drop(replica);
    let before = fs::read(&file)?;

    let signer = member::get(state.token.as_deref())?;
    let mut vault = open(&state.directory, signer).await?;
    member::add(&mut vault, "/".into(), identity::id(&outsider));
    let failure = sign(vault)
        .await
        .err()
        .expect("previous ciphertext is unreadable");
    assert_eq!(
        failure.downcast::<Rejection>()?,
        Rejection::UnreadableSecret
    );
    assert_eq!(before, fs::read(&file)?);
    Ok(())
}

#[tokio::test]
async fn retries_delivery_of_exactly_the_committed_bytes_without_peers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish_ops(&state, vec![]).await;
    let version =
        publish_pending(&state, vec![Operation::Set("/KEY".into(), "value".into())]).await;

    let file = dir.path().join("vaultemort.json");
    let committed = fs::read(&file)?;
    let member = identity::parse_token(state.token.as_deref())?;
    assert_eq!(
        vault_utils::verify(&committed, &identity::vault_id(&member), member.root)?
            .content
            .version,
        version
    );

    let receipt = {
        let replica = storage::lock(&state.directory)?;
        let pending = storage::pending_revision(&replica)?.unwrap();
        storage::broadcast_receipt(&replica, pending)?
    };
    mesh::broadcast(&state.directory, &state.network, &member, receipt).await?;

    assert_eq!(fs::read(file)?, committed);
    let replica = storage::lock(&state.directory)?;
    assert!(storage::pending_revision(&replica)?.is_none());
    Ok(())
}

#[tokio::test]
async fn inbound_bytes_must_match_the_replica_binding_and_pinned_root() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let a = root(&dir.path().join("a"));
    publish_ops(&a, vec![]).await;
    let bytes_a = fs::read(a.directory.join("vaultemort.json"))?;

    let b = root(&dir.path().join("b"));
    publish_ops(&b, vec![]).await;
    let file = b.directory.join("vaultemort.json");
    let before = fs::read(&file)?;

    let member_a = member::get(a.token.as_deref())?;
    let member_b = member::get(b.token.as_deref())?;
    assert!(!accept_publication(&b.directory, &member_a, &bytes_a, |_| {}).await?);
    assert!(!accept_publication(&b.directory, &member_b, &bytes_a, |_| {}).await?);
    assert!(!accept_publication(&b.directory, &member_a, &before, |_| {}).await?);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

#[tokio::test]
async fn resolving_non_root_credentials_does_not_authorize_an_admin_list_change() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let state = root(dir.path());
    publish_ops(&state, vec![]).await;

    let enrolled = new_signer(&state);
    enroll(&state, &enrolled.id).await;
    let candidate = new_signer(&state);
    let non_root = member::get(enrolled.state.token.as_deref())?;
    let mut vault = open(&state.directory, non_root).await?;
    let candidate_id: EndpointId = candidate.id.parse()?;

    assert_eq!(
        admin::remove(&mut vault, candidate_id),
        Err(Rejection::Unauthorized)
    );
    assert_eq!(
        admin::add(&mut vault, candidate_id),
        Err(Rejection::Unauthorized)
    );

    vault.content.admins.insert(candidate_id);
    let error = sign(vault)
        .await
        .err()
        .expect("only a pinned root can seal an admin change");
    assert_eq!(error.downcast::<Rejection>()?, Rejection::Unauthorized);
    Ok(())
}

#[tokio::test]
async fn a_new_root_authorization_outweighs_a_later_timestamp_from_a_revoked_admin() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(directory.path());
    publish_ops(&root, vec![]).await;

    let admin = new_signer(&root);
    enroll(&root, &admin.id).await;
    publish_ops(
        &admin.state,
        vec![Operation::Set("/secret".into(), "value".into())],
    )
    .await;

    let file = directory.path().join("vaultemort.json");
    let mut stale: SignedVault = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    stale.content.version += 86_400;
    let admin_member = identity::parse_token(admin.state.token.as_deref()).unwrap();
    let payload = vault_utils::vault_payload(&stale.content).unwrap();
    stale.vault_signature = identity::sign(&admin_member.secret_key, &payload);

    let removal = remove_admin::RawParams {
        directory: root.directory.clone(),
        token: root.token.clone(),
        network: root.network.clone(),
        id: admin.id,
    };
    assert!(remove_admin::remove_admin_usecase(removal).await.is_ok());
    let before = fs::read(&file).unwrap();

    let member = identity::parse_token(root.token.as_deref()).unwrap();
    let bytes = serde_json::to_vec(&stale).unwrap();
    let accepted = accept_publication(&root.directory, &member, &bytes, |_| {})
        .await
        .unwrap();
    assert!(!accepted);
    assert_eq!(fs::read(&file).unwrap(), before);
}
