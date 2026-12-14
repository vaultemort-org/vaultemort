mod main;

use super::vault::Vault;
use crate::{
    Member,
    utils::{error::Rejection, identity},
};
use iroh::EndpointId;

pub(crate) use main::{add, get, issue, list, remove};

#[cfg(test)]
use {
    super::{admin, vault},
    crate::{Storage, usecases::publish_vault::Operation},
    anyhow::Result,
    tempfile::tempdir,
};

#[cfg(test)]
mod test;
