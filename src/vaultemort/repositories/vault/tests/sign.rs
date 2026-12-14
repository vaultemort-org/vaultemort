use super::*;

mod when_reencryption_fails {
    use super::*;

    #[tokio::test]
    async fn it_preserves_the_accepted_revision_and_grants() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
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
        let unreadable =
            encryption::encrypt(b"secret", &BTreeSet::from([identity::id(&outsider)]))?;
        signed.content.secrets.insert("/KEY".into(), unreadable);
        let payload = vault_utils::vault_payload(&signed.content)?;
        signed.vault_signature = identity::sign(&owner.secret_key, &payload);
        let bytes = serde_json::to_vec(&signed)?;
        fs::write(&file, bytes)?;
        let before = fs::read(&file)?;

        let signer = member::get(state.token.as_deref())?;
        let mut vault = open(&storage, signer).await?;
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
}

mod when_a_non_root_signer_changes_admins {
    use super::*;

    #[tokio::test]
    async fn it_rejects_the_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let state = root(dir.path());
        let storage = Storage::file(&state.vault_file);
        publish_ops(&state, vec![]).await;

        let enrolled = new_signer(&state);
        enroll(&state, &enrolled.id).await;
        let candidate = new_signer(&state);
        let non_root = member::get(enrolled.state.token.as_deref())?;
        let mut vault = open(&storage, non_root).await?;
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
}
