mod main;

use super::vault::Vault;
use crate::{
    Member,
    utils::{error::Rejection, identity},
};
use iroh::EndpointId;

pub(crate) use main::{add, issue, list, remove, require_removable, require_root};

#[cfg(test)]
use {
    super::vault,
    crate::{Storage, usecases::publish_vault::Operation},
    anyhow::Result,
    tempfile::tempdir,
};

#[cfg(test)]
mod test;
