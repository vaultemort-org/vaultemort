use crate::utils::identity::{self, SignatureRecord};
use iroh::SecretKey;

#[test]
fn token_round_trips_root_topic_and_secret_key() {
    let root = identity::issue_root();
    assert!(identity::is_root(&root));
    assert_eq!(identity::id(&root), root.root);

    let parsed = identity::parse_token(Some(&identity::token(&root))).unwrap();
    assert_eq!(identity::id(&parsed), identity::id(&root));
    assert_eq!(parsed.root, root.root);
    assert_eq!(identity::vault_id(&parsed), identity::vault_id(&root));
    assert_eq!(identity::token(&parsed), identity::token(&root));

    let peer_a = SecretKey::generate().public();
    let peer_b = SecretKey::generate().public();
    let node = identity::issue_for(
        root.root,
        root.topic.clone(),
        vec![peer_a, root.root, peer_b, peer_a],
    );
    assert!(!identity::is_root(&node));
    assert_eq!(node.root, root.root);
    assert_eq!(node.peers, vec![peer_a, peer_b]);
    assert_eq!(identity::vault_id(&node), identity::vault_id(&root));
    assert_ne!(identity::id(&node), identity::id(&root));

    let node_token = identity::token(&node);
    let parts: Vec<&str> = node_token.split('.').collect();
    assert_eq!(parts.len(), 5);
    assert_eq!(parts[0], root.root.to_string());
    assert_eq!(parts[1], peer_a.to_string());
    assert_eq!(parts[2], peer_b.to_string());

    let parsed_node = identity::parse_token(Some(&node_token)).unwrap();
    assert_eq!(parsed_node.root, root.root);
    assert_eq!(parsed_node.peers, vec![peer_a, peer_b]);
    assert_eq!(identity::id(&parsed_node), identity::id(&node));
    assert_eq!(identity::token(&parsed_node), node_token);
}

#[test]
fn rejects_malformed_tokens_and_node_ids() {
    let root = identity::issue_root();
    let token = identity::token(&root);

    for invalid in [
        None,
        Some(""),
        Some("no-dots"),
        Some("only.two"),
        Some("a.b.c.d"),
        Some(&token.to_uppercase()),
    ] {
        assert!(identity::parse_token(invalid).is_err());
    }

    let id = identity::id(&root).to_string();
    assert_eq!(identity::parse_id(&id).unwrap(), identity::id(&root));
    assert!(identity::parse_id(&id.to_uppercase()).is_err());
    assert!(identity::parse_id("not-an-id").is_err());
}

#[test]
fn debug_formatting_never_exposes_private_keys_or_topics() {
    let root = identity::issue_root();
    let secret_hex = hex::encode(root.secret_key.to_bytes());
    let topic_hex = identity::topic_hex(&root.topic);

    let member_debug = format!("{root:?}");
    let topic_debug = format!("{:?}", root.topic);

    assert!(!member_debug.contains(&secret_hex));
    assert!(!member_debug.contains(&topic_hex));
    assert!(!topic_debug.contains(&topic_hex));
}

#[test]
fn mesh_topic_derives_distinct_deterministic_namespace_and_author() {
    let topic = identity::generate_topic();
    let parsed = identity::parse_topic(&identity::topic_hex(&topic)).unwrap();

    assert_eq!(
        identity::topic_vault_id(&parsed),
        identity::topic_vault_id(&topic)
    );
    assert_eq!(
        identity::topic_namespace(&parsed).id(),
        identity::topic_namespace(&topic).id()
    );
    assert_eq!(
        identity::topic_author(&parsed).id(),
        identity::topic_author(&topic).id()
    );
    assert_ne!(
        identity::topic_namespace(&parsed).id().as_bytes(),
        identity::topic_author(&parsed).id().as_bytes()
    );
    assert_ne!(
        identity::topic_vault_id(&identity::generate_topic()),
        identity::topic_vault_id(&topic)
    );
}

#[test]
fn ed25519_signatures_verify_only_their_exact_payload_and_canonical_hex() {
    let key = SecretKey::generate();
    let record = identity::sign(&key, b"vault-payload");

    assert_eq!(record.signer, key.public());
    assert!(identity::verify_signature(&record, b"vault-payload").is_ok());
    assert!(identity::verify_signature(&record, b"tampered").is_err());

    let uppercase = SignatureRecord {
        signer: record.signer,
        signature: record.signature.to_uppercase(),
    };
    assert!(identity::verify_signature(&uppercase, b"vault-payload").is_err());

    let wrong_signer = SignatureRecord {
        signer: SecretKey::generate().public(),
        signature: record.signature,
    };
    assert!(identity::verify_signature(&wrong_signer, b"vault-payload").is_err());
}
