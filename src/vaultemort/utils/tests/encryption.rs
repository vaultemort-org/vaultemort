use crate::utils::encryption::{
    decrypt, encrypt, public_to_age_recipient, secret_to_age_identity, validate_ciphertext,
};
use iroh::SecretKey;
use std::collections::BTreeSet;

#[test]
fn ed25519_to_x25519_private_and_public_conversions_match() {
    for _ in 0..8 {
        let key = SecretKey::generate();
        let identity = secret_to_age_identity(&key).unwrap();
        let recipient = public_to_age_recipient(key.public()).unwrap();

        assert_eq!(identity.to_public().to_string(), recipient.to_string());
    }
}

#[test]
fn only_listed_iroh_recipients_can_decrypt() {
    let alice = SecretKey::generate();
    let bob = SecretKey::generate();
    let outsider = SecretKey::generate();

    let recipients = BTreeSet::from([alice.public(), bob.public()]);
    let ciphertext = encrypt(b"top secret", &recipients).unwrap();

    assert!(validate_ciphertext(&ciphertext).is_ok());
    assert_eq!(decrypt(&ciphertext, &alice).unwrap(), b"top secret");
    assert_eq!(decrypt(&ciphertext, &bob).unwrap(), b"top secret");
    assert!(decrypt(&ciphertext, &outsider).is_err());
}

#[test]
fn rejects_malformed_ciphertext() {
    assert!(validate_ciphertext("not base64!").is_err());
    assert!(validate_ciphertext("aGVsbG8=").is_err());
}
