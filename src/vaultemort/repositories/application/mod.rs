mod main;

use super::secret::{Environment, changed_environment};
use crate::Member;
use anyhow::{Context, Result};
use nix::{
    errno::Errno,
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use std::{
    ffi::OsString,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    sync::watch,
    time::{self, Instant},
};
use tokio_util::sync::CancellationToken;

pub(crate) use main::supervise;

pub(crate) struct Application {
    pub prefix: String,
    pub command: Vec<OsString>,
}

#[derive(Default)]
struct ProcessState {
    process: Option<(Child, Pid)>,
    environment: Option<Environment>,
    revision: Option<PathBuf>,
}

#[cfg(test)]
use {
    crate::{usecases::publish_vault::Operation, utils::identity},
    std::fs,
    tokio::time::{sleep, timeout},
};

#[cfg(test)]
mod test;
