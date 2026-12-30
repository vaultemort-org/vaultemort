mod main;

#[cfg(not(target_arch = "wasm32"))]
use super::vault;
use super::vault::Vault;
use crate::utils::{encryption, error::Rejection, identity, vault as vault_utils};

#[cfg(not(target_arch = "wasm32"))]
use crate::{Member, Storage};

#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;
use anyhow::{Result, ensure};
use iroh::SecretKey;

#[cfg(not(target_arch = "wasm32"))]
use iroh_blobs::Hash;
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use std::{ffi::OsString, os::unix::ffi::OsStringExt};

#[cfg(not(target_arch = "wasm32"))]
pub(super) use main::changed_environment;
pub(crate) use main::{delete, get, list, list_paths, read, set};

pub(crate) enum ReadableSecret {
    Staged(Vec<u8>),
    Encrypted {
        ciphertext: String,
        secret_key: Box<SecretKey>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) type Environment = BTreeMap<String, OsString>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::member;
    use crate::test_support::{publish, root};
    use crate::usecases::publish_vault::Operation;
    use tempfile::tempdir;

    mod changed_environment;
    mod get;
}
