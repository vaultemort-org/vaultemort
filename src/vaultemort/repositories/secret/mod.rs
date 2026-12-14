mod main;

use super::vault::{self, Vault};
use crate::{
    Member, Storage,
    utils::{encryption, error::Rejection, identity, vault as vault_utils},
};
use anyhow::{Context, Result, ensure};
use iroh::SecretKey;
use iroh_blobs::Hash;
use std::{collections::BTreeMap, ffi::OsString, os::unix::ffi::OsStringExt};

pub(super) use main::changed_environment;
pub(crate) use main::{delete, get, list, list_paths, read, set};

pub(crate) enum ReadableSecret {
    Staged(Vec<u8>),
    Encrypted {
        ciphertext: String,
        secret_key: Box<SecretKey>,
    },
}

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
