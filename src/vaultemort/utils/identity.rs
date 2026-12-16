use anyhow::{Result, anyhow, ensure};
use ed25519_dalek::SigningKey;
use iroh::{EndpointId, SecretKey, Signature};
use iroh_gossip::TopicId;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, PartialEq, Eq, ZeroizeOnDrop)]
pub struct MeshTopic([u8; 32]);

impl fmt::Debug for MeshTopic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MeshTopic(..)")
    }
}

#[derive(Clone)]
pub struct Member {
    pub(crate) root: EndpointId,
    pub(crate) peers: Vec<EndpointId>,
    pub(crate) topic: MeshTopic,
    pub(crate) secret_key: SecretKey,
}

impl fmt::Debug for Member {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Member")
            .field("id", &id(self))
            .field("root", &self.root)
            .field("peers", &self.peers)
            .field("vault_id", &vault_id(self))
            .finish()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignatureRecord {
    pub signer: EndpointId,
    pub signature: String,
}

pub(crate) fn generate_topic() -> MeshTopic {
    let mut bytes = SecretKey::generate().to_bytes();
    let topic = MeshTopic(bytes);
    bytes.zeroize();
    topic
}

pub(crate) fn parse_topic(value: &str) -> Result<MeshTopic> {
    let bytes = decode_hex_32(value).ok_or_else(|| anyhow!("invalid mesh topic ID"))?;
    let topic = MeshTopic(bytes);
    Ok(topic)
}

pub(crate) fn topic_hex(topic: &MeshTopic) -> String {
    hex::encode(topic.0)
}

pub(crate) fn gossip_topic_id(topic: &MeshTopic) -> TopicId {
    let derived = blake3::derive_key("vaultemort-gossip-v2", &topic.0);
    TopicId::from_bytes(derived)
}

pub(crate) fn topic_sync_key(topic: &MeshTopic) -> [u8; 32] {
    blake3::derive_key("vaultemort-sync-mac-v1", &topic.0)
}

pub(crate) fn topic_vault_id(topic: &MeshTopic) -> String {
    // Keep legacy iroh-docs namespace/author derivation strings so existing vault IDs stay stable.
    let namespace_seed = blake3::derive_key("vaultemort-namespace-v1", &topic.0);
    let author_seed = blake3::derive_key("vaultemort-author-v1", &topic.0);
    let namespace_id = SigningKey::from_bytes(&namespace_seed).verifying_key();
    let author_id = SigningKey::from_bytes(&author_seed).verifying_key();

    let mut hasher = blake3::Hasher::new();
    hasher.update(namespace_id.as_bytes());
    hasher.update(author_id.as_bytes());

    hasher.finalize().to_hex().to_string()
}

pub fn parse_token(token: Option<&str>) -> Result<Member> {
    let token = token.ok_or_else(|| anyhow!("missing node token"))?;
    let parts: Vec<&str> = token.split('.').collect();
    ensure!(
        parts.len() >= 3,
        "a token must be <root_id>[.<peer_id>...].<mesh_topic_id>.<secret_key>"
    );

    let root = parse_id(parts[0]).map_err(|_| anyhow!("invalid root ID in token"))?;
    let mut raw_peers = Vec::with_capacity(parts.len() - 3);
    for part in &parts[1..parts.len() - 2] {
        let peer = parse_id(part).map_err(|_| anyhow!("invalid peer ID in token"))?;
        raw_peers.push(peer);
    }

    let topic = parse_topic(parts[parts.len() - 2])?;
    let mut secret_bytes = decode_hex_32(parts[parts.len() - 1])
        .ok_or_else(|| anyhow!("invalid private key in token"))?;
    let secret_key = SecretKey::from_bytes(&secret_bytes);
    secret_bytes.zeroize();

    let peers = normalize_peers(root, raw_peers);
    let member = Member {
        root,
        peers,
        topic,
        secret_key,
    };
    Ok(member)
}

#[cfg(test)]
pub(crate) fn issue_root() -> Member {
    issue_root_with_peers(Vec::new())
}

pub(crate) fn issue_root_with_peers(peers: Vec<EndpointId>) -> Member {
    let secret_key = SecretKey::generate();
    let root = secret_key.public();
    let topic = generate_topic();
    let peers = normalize_peers(root, peers);

    Member {
        root,
        peers,
        topic,
        secret_key,
    }
}

pub(crate) fn issue_for(root: EndpointId, topic: MeshTopic, peers: Vec<EndpointId>) -> Member {
    let peers = normalize_peers(root, peers);
    Member {
        root,
        peers,
        topic,
        secret_key: SecretKey::generate(),
    }
}

pub fn id(member: &Member) -> EndpointId {
    member.secret_key.public()
}

pub(crate) fn is_root(member: &Member) -> bool {
    id(member) == member.root
}

pub fn vault_id(member: &Member) -> String {
    topic_vault_id(&member.topic)
}

pub fn token(member: &Member) -> String {
    let mut secret_bytes = member.secret_key.to_bytes();
    let secret_hex = hex::encode(secret_bytes);
    secret_bytes.zeroize();

    let mut parts = Vec::with_capacity(member.peers.len() + 3);
    parts.push(member.root.to_string());
    for peer in &member.peers {
        parts.push(peer.to_string());
    }
    parts.push(topic_hex(&member.topic));
    parts.push(secret_hex);

    parts.join(".")
}

pub fn sign_for_member(member: &Member, payload: &[u8]) -> SignatureRecord {
    sign(&member.secret_key, payload)
}

pub fn sign(key: &SecretKey, payload: &[u8]) -> SignatureRecord {
    let signature = key.sign(payload);
    SignatureRecord {
        signer: key.public(),
        signature: hex::encode(signature.to_bytes()),
    }
}

pub fn verify_signature(record: &SignatureRecord, payload: &[u8]) -> Result<()> {
    ensure!(
        is_lowercase_hex(&record.signature, Signature::LENGTH * 2),
        "invalid signature encoding"
    );

    let bytes = hex::decode(&record.signature)?;
    let signature =
        Signature::try_from(bytes.as_slice()).map_err(|_| anyhow!("invalid Ed25519 signature"))?;

    record
        .signer
        .verify(payload, &signature)
        .map_err(|_| anyhow!("signature does not match signer"))?;
    Ok(())
}

pub fn parse_id(value: &str) -> Result<EndpointId> {
    let bytes = decode_hex_32(value).ok_or_else(|| anyhow!("invalid node ID"))?;
    let id = EndpointId::from_bytes(&bytes).map_err(|_| anyhow!("invalid node ID"))?;
    Ok(id)
}

// support
fn normalize_peers(root: EndpointId, peers: Vec<EndpointId>) -> Vec<EndpointId> {
    let mut unique = Vec::with_capacity(peers.len());
    for peer in peers {
        if peer != root && !unique.contains(&peer) {
            unique.push(peer);
        }
    }
    unique
}

fn decode_hex_32(value: &str) -> Option<[u8; 32]> {
    if !is_lowercase_hex(value, 64) {
        return None;
    }

    let mut bytes = [0u8; 32];
    hex::decode_to_slice(value, &mut bytes).ok()?;
    Some(bytes)
}

fn is_lowercase_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}
