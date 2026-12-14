mod main;

use super::vault::Vault;
use crate::{
    Member,
    utils::{error::Rejection, identity},
};
use iroh::EndpointId;

pub(crate) use main::{add, issue, list, remove, require_removable, require_root};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::vault;
    use crate::test_support::{publish, root};
    use crate::{Storage, usecases::publish_vault::Operation};
    use anyhow::Result;
    use tempfile::tempdir;

    mod add;
    mod issue;
    mod require_root;
}
