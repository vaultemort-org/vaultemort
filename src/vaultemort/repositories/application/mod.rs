mod main;

use super::secret::{Environment, changed_environment};
use crate::{Member, Storage};
use anyhow::{Context, Result};
use iroh_blobs::Hash;
use nix::{
    errno::Errno,
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use std::{ffi::OsString, os::unix::process::ExitStatusExt, time::Duration};
use tokio::{
    process::{Child, Command},
    sync::watch,
    time::{self, Instant},
};
use tokio_util::sync::CancellationToken;

pub(crate) use main::supervise;

pub(crate) struct Application {
    pub path: String,
    pub command: Vec<OsString>,
}

#[derive(Default)]
struct ProcessState {
    process: Option<(Child, Pid)>,
    environment: Option<Environment>,
    revision: Option<Hash>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{publish, root};
    use crate::{usecases::publish_vault::Operation, utils::identity};
    use std::fs;
    use tokio::time::{sleep, timeout};

    mod supervise;
}
