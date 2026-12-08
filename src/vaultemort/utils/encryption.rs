#![allow(
    deprecated,
    reason = "Iroh Ed25519 keys convert to classic age X25519 keys"
)]

use age::{Recipient, x25519};
use anyhow::{Context, Result, anyhow};
use base64::{Engine, engine::general_purpose::STANDARD};
use bech32::{Bech32, Hrp};
use ed25519_dalek::{SigningKey, VerifyingKey};
use iroh::{EndpointId, SecretKey};
use std::{collections::BTreeSet, io::Write};
use zeroize::Zeroize;

const AGE_SECRET_HRP: Hrp = Hrp::parse_unchecked("AGE-SECRET-KEY-");
const AGE_RECIPIENT_HRP: Hrp = Hrp::parse_unchecked("age");

/// Converts an Iroh Ed25519 SecretKey into an age X25519 Identity via SHA-512 expansion
/// (RFC 8032), never by reinterpreting raw Ed25519 seed bytes.
pub(crate) fn secret_to_age_identity(key: &SecretKey) -> Result<x25519::Identity> {
    let mut seed = key.to_bytes();
    let signing = SigningKey::from_bytes(&seed);
    let mut scalar = signing.to_scalar_bytes();
    seed.zeroize();

    let mut encoded = bech32::encode::<Bech32>(AGE_SECRET_HRP, &scalar)
        .context("unable to encode derived age identity")?;
    let mut upper = encoded.to_uppercase();
    let result = upper
        .parse()
        .map_err(|_| anyhow!("unable to parse derived age identity"));

    scalar.zeroize();
    encoded.zeroize();
    upper.zeroize();

    result
}

/// Converts an Iroh Ed25519 EndpointId into an age X25519 Recipient using the
/// Curve25519 birational map (Edwards to Montgomery).
pub(crate) fn public_to_age_recipient(id: EndpointId) -> Result<x25519::Recipient> {
    let verifying = VerifyingKey::from_bytes(id.as_bytes())
        .map_err(|_| anyhow!("invalid Ed25519 public key"))?;
    let montgomery = verifying.to_montgomery().to_bytes();

    let encoded = bech32::encode::<Bech32>(AGE_RECIPIENT_HRP, &montgomery)
        .context("unable to encode derived age recipient")?;
    let recipient = encoded
        .parse()
        .map_err(|_| anyhow!("unable to parse derived age recipient"))?;

    Ok(recipient)
}

pub(crate) fn encrypt(plaintext: &[u8], recipients: &BTreeSet<EndpointId>) -> Result<String> {
    let mut keys = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        keys.push(public_to_age_recipient(*recipient)?);
    }

    let age_recipients = keys.iter().map(|key| key as &dyn Recipient);
    let encryptor = age::Encryptor::with_recipients(age_recipients)?;

    let mut ciphertext = Vec::new();
    let mut writer = encryptor.wrap_output(&mut ciphertext)?;
    writer.write_all(plaintext)?;
    writer.finish()?;

    let encoded = STANDARD.encode(ciphertext);
    Ok(encoded)
}

pub(crate) fn decrypt(value: &str, key: &SecretKey) -> Result<Vec<u8>> {
    let ciphertext = STANDARD
        .decode(value)
        .context("invalid ciphertext encoding")?;
    let identity = secret_to_age_identity(key)?;
    let plaintext =
        age::decrypt(&identity, &ciphertext).map_err(|_| anyhow!("unable to decrypt secret"))?;

    Ok(plaintext)
}

pub(crate) fn validate_ciphertext(value: &str) -> Result<()> {
    let bytes = STANDARD
        .decode(value)
        .context("invalid ciphertext encoding")?;
    age::Decryptor::new(bytes.as_slice()).context("invalid age ciphertext")?;
    Ok(())
}
