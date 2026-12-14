use super::*;

#[tokio::test]
async fn sets_lists_and_removes_encrypted_admin_only_labels() {
    let dir = tempdir().unwrap();
    let state = root(dir.path());
    let member = identity::parse_token(new_signer(&state).state.token.as_deref()).unwrap();
    let member_id = identity::id(&member).to_string();

    publish(
        &state,
        vec![
            Operation::AddMember("/".into(), member_id.clone()),
            Operation::SetLabel(member_id.clone(), "  Production API  ".into()),
        ],
    )
    .await;

    let labels = list_labels_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        labels,
        BTreeMap::from([(member_id.clone(), "Production API".into())])
    );

    assert!(matches!(
        list_labels_usecase(RawParams {
            sync: SyncOptions::default(),
            storage: Storage::file(&state.vault_file),
            token: Some(identity::token(&member)),
        })
        .await,
        Err(UsecaseError::InvalidParams(ParamError::Unauthorized))
    ));

    let bytes = std::fs::read(dir.path().join("vaultemort.json")).unwrap();
    let signed: crate::SignedVault = serde_json::from_slice(&bytes).unwrap();
    assert!(crate::utils::vault::decrypt_labels(&signed.content, &member).is_err());

    enroll(&state, &member_id).await;
    let listed = list_labels_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: Some(identity::token(&member)),
    })
    .await
    .unwrap();
    assert_eq!(listed, labels);

    remove_admin::remove_admin_usecase(remove_admin::RawParams {
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
        sync: SyncOptions::new(state.network.clone()),
        id: member_id.clone(),
    })
    .await
    .unwrap();
    let bytes = std::fs::read(dir.path().join("vaultemort.json")).unwrap();
    let signed: crate::SignedVault = serde_json::from_slice(&bytes).unwrap();
    assert!(crate::utils::vault::decrypt_labels(&signed.content, &member).is_err());

    publish(&state, vec![Operation::RemoveLabel(member_id.clone())]).await;

    let labels = list_labels_usecase(RawParams {
        sync: SyncOptions::default(),
        storage: Storage::file(&state.vault_file),
        token: state.token.clone(),
    })
    .await
    .unwrap();
    assert!(labels.is_empty());
}
