use crate::utils::{
    encryption, identity,
    vault::{
        self, decrypt_secrets_with_changed_readers, encrypt_and_sign, is_clock_behind,
        is_directory_path, is_metadata_key, is_metadata_value, is_secret_path,
    },
};
use iroh::SecretKey;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn accepts_valid_secret_paths_and_directory_paths() {
    for valid in ["/KEY", "/app/KEY", "/app/db.host_1-a"] {
        assert!(is_secret_path(valid));
    }
    for invalid in ["", "KEY", "/", "/app/", "/app//KEY", "/../KEY", "/a b"] {
        assert!(!is_secret_path(invalid));
    }
    for valid in ["/", "/app/", "/app/sub/"] {
        assert!(is_directory_path(valid));
    }
    for invalid in ["", "app/", "/app", "/app//", "/../"] {
        assert!(!is_directory_path(invalid));
    }
}

#[test]
fn validates_metadata_keys_and_values() {
    let max_key = "a".repeat(512);
    for valid in [
        "member:abc123:label",
        "secret:/app/DB:note",
        "secret:/app/DB:rotation",
        "secret:/app/DB:tag:prod",
        max_key.as_str(),
    ] {
        assert!(is_metadata_key(valid));
    }

    let too_long_key = "a".repeat(513);
    for invalid in [
        "",
        ":leading",
        "trailing:",
        "secret:/app/DB::note",
        "secret:/app/DB:has space",
        "secret:/app/DB:new\nline",
        too_long_key.as_str(),
    ] {
        assert!(!is_metadata_key(invalid));
    }

    assert!(is_metadata_value("note"));
    assert!(is_metadata_value(&"x".repeat(16_384)));
    assert!(!is_metadata_value(""));
    assert!(!is_metadata_value("   \n\t "));
    assert!(!is_metadata_value(&"x".repeat(16_385)));
}

#[test]
fn verifies_signed_vault_and_rejects_duplicate_keys_tampering_and_wrong_root() {
    let root = identity::issue_root();
    let vault_id = identity::vault_id(&root);
    let content = vault::initial(vault_id.clone(), root.root);
    let signed = encrypt_and_sign(content, BTreeMap::new(), None, &root.secret_key, None).unwrap();
    let json = serde_json::to_string(&signed).unwrap();

    assert!(vault::verify(json.as_bytes(), &vault_id, root.root).is_ok());

    let version_str = signed.content.version.to_string();
    let bumped_version = (signed.content.version + 1).to_string();
    let padded_version = format!("0{version_str}");

    for invalid in [
        json.replace(
            "\"schema_version\":1,",
            "\"schema_version\":1,\"schema_version\":1,",
        ),
        json.replace(
            &format!("\"{version_str}\""),
            &format!("\"{bumped_version}\""),
        ),
        json.replace(
            &format!("\"{version_str}\""),
            &format!("\"{padded_version}\""),
        ),
        json.replace("\"secrets\":{}", "\"secrets\":{},\"foreign\":true"),
    ] {
        assert!(vault::verify(invalid.as_bytes(), &vault_id, root.root).is_err());
    }

    let other_root = SecretKey::generate().public();
    assert!(vault::verify(json.as_bytes(), &"0".repeat(64), root.root).is_err());
    assert!(vault::verify(json.as_bytes(), &vault_id, other_root).is_err());
}

#[test]
fn readers_are_the_admins_plus_whole_segment_path_grants() {
    let admin = SecretKey::generate().public();
    let reader = SecretKey::generate().public();

    let mut content = vault::initial("0".repeat(64), admin);
    content
        .access
        .insert("/app/".into(), BTreeSet::from([reader]));

    assert_eq!(
        vault::recipients(&content, "/app/KEY"),
        BTreeSet::from([admin, reader])
    );
    assert_eq!(
        vault::recipients(&content, "/application/KEY"),
        BTreeSet::from([admin])
    );
}

#[test]
fn reencrypts_only_secrets_whose_readers_changed_and_keeps_versions_monotonic() {
    let root = identity::issue_root();
    let worker = identity::issue_for(root.root, root.topic.clone(), Vec::new());

    let initial = vault::initial(identity::vault_id(&root), root.root);
    let first = encrypt_and_sign(
        initial,
        BTreeMap::from([
            ("/app/KEY".into(), b"app".to_vec()),
            ("/other/KEY".into(), b"other".to_vec()),
        ]),
        None,
        &root.secret_key,
        None,
    )
    .unwrap();

    let mut next = first.content.clone();
    next.access
        .insert("/app/".into(), BTreeSet::from([identity::id(&worker)]));

    let mut writes = BTreeMap::new();
    decrypt_secrets_with_changed_readers(&root, &first.content, &next, &mut writes).unwrap();
    assert_eq!(
        writes,
        BTreeMap::from([("/app/KEY".into(), b"app".to_vec())])
    );

    let second =
        encrypt_and_sign(next, writes, None, &root.secret_key, Some(first.clone())).unwrap();
    assert!(second.content.version > first.content.version);
    assert_eq!(second.admins_signature, first.admins_signature);
    assert_eq!(
        second.content.secrets["/other/KEY"],
        first.content.secrets["/other/KEY"]
    );
    assert_eq!(
        encryption::decrypt(&second.content.secrets["/app/KEY"], &worker.secret_key).unwrap(),
        b"app"
    );

    let mut future = second.clone();
    future.content.version = u64::MAX - 1;
    assert!(is_clock_behind(&future, &future.content).unwrap());
}
