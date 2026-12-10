mod main;

use super::vault::{self, Vault};
use crate::{
    Member,
    utils::{encryption, error::Rejection, identity, vault as vault_utils},
};
use anyhow::{Context, Result, ensure};
use iroh::SecretKey;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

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
use {super::member, crate::usecases::publish_vault::Operation, tempfile::tempdir};

#[cfg(test)]
mod test;
