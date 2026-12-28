use super::*;

mod when_an_admin_manages_metadata {
    use super::*;

    #[tokio::test]
    async fn it_sets_lists_filters_and_removes_entries() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        let member = identity::parse_token(new_signer(&state).state.token.as_deref()).unwrap();
        let member_id = identity::id(&member).to_string();
        let member_key = format!("member:{member_id}:label");
        let secret_note_key = "secret:/app/DB:note".to_owned();
        let sibling_note_key = "secret:/app/DB_BACKUP:note".to_owned();

        publish(
            &state,
            vec![
                Operation::Set("/app/DB".into(), "primary".into()),
                Operation::Set("/app/DB_BACKUP".into(), "backup".into()),
                Operation::SetMetadata(member_key.clone(), "Production API".into()),
                Operation::SetMetadata(secret_note_key.clone(), "Primary database".into()),
                Operation::SetMetadata(sibling_note_key.clone(), "Backup database".into()),
            ],
        )
        .await;

        let all_entries = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: None,
        })
        .await
        .unwrap();
        let expected_all = BTreeMap::from([
            (member_key.clone(), "Production API".into()),
            (secret_note_key.clone(), "Primary database".into()),
            (sibling_note_key.clone(), "Backup database".into()),
        ]);
        assert_eq!(all_entries, expected_all);

        let empty_prefix_entries = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: Some(String::new()),
        })
        .await
        .unwrap();
        assert_eq!(empty_prefix_entries, expected_all);

        let member_entries = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: Some("member:".into()),
        })
        .await
        .unwrap();
        assert_eq!(
            member_entries,
            BTreeMap::from([(member_key.clone(), "Production API".into())])
        );

        let secret_entries = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: Some("secret:/app/DB:".into()),
        })
        .await
        .unwrap();
        assert_eq!(
            secret_entries,
            BTreeMap::from([(secret_note_key.clone(), "Primary database".into())])
        );

        publish(
            &state,
            vec![
                Operation::RemoveMetadata("secret:/missing:note".into()),
                Operation::Delete("/app/DB".into()),
            ],
        )
        .await;

        let remaining = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: None,
        })
        .await
        .unwrap();
        assert_eq!(
            remaining,
            BTreeMap::from([
                (member_key.clone(), "Production API".into()),
                (sibling_note_key.clone(), "Backup database".into()),
            ])
        );

        publish(
            &state,
            vec![
                Operation::RemoveMetadata(member_key),
                Operation::RemoveMetadata(sibling_note_key),
            ],
        )
        .await;

        let empty = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            prefix: None,
        })
        .await
        .unwrap();
        assert!(empty.is_empty());

        let bytes = std::fs::read(&state.vault_file).unwrap();
        let signed: crate::SignedVault = serde_json::from_slice(&bytes).unwrap();
        assert!(signed.content.metadata.is_none());
    }
}

mod when_admin_membership_changes {
    use super::*;

    #[tokio::test]
    async fn it_encrypts_metadata_for_current_admins_only() {
        let dir = tempdir().unwrap();
        let state = root(dir.path());
        let member = identity::parse_token(new_signer(&state).state.token.as_deref()).unwrap();
        let member_id = identity::id(&member).to_string();
        let member_key = format!("member:{member_id}:label");

        publish(
            &state,
            vec![
                Operation::AddMember("/".into(), member_id.clone()),
                Operation::SetMetadata(member_key.clone(), "Production API".into()),
            ],
        )
        .await;

        assert!(matches!(
            list_metadata_usecase(RawParams {
                sync: SyncOptions::default(),
                storage: Storage::file(&state.vault_file),
                token: Some(identity::token(&member)),
                prefix: None,
            })
            .await,
            Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
        ));

        let bytes = std::fs::read(&state.vault_file).unwrap();
        let signed: crate::SignedVault = serde_json::from_slice(&bytes).unwrap();
        assert!(crate::utils::vault::decrypt_metadata(&signed.content, &member).is_err());

        enroll(&state, &member_id).await;

        let listed_by_admin = list_metadata_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: Some(identity::token(&member)),
            prefix: None,
        })
        .await
        .unwrap();
        assert_eq!(
            listed_by_admin,
            BTreeMap::from([(member_key, "Production API".into())])
        );

        remove_admin::remove_admin_usecase(remove_admin::RawParams {
            storage: Storage::file(&state.vault_file),
            token: state.token.clone(),
            sync: SyncOptions::new(state.network.clone()),
            id: member_id,
        })
        .await
        .unwrap();

        let bytes = std::fs::read(&state.vault_file).unwrap();
        let signed: crate::SignedVault = serde_json::from_slice(&bytes).unwrap();
        assert!(crate::utils::vault::decrypt_metadata(&signed.content, &member).is_err());
    }
}
