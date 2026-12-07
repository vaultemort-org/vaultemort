use super::*;

pub(crate) async fn supervise(
    directory: &Path,
    member: &Member,
    app: Application,
    ready: watch::Receiver<bool>,
    shutdown: CancellationToken,
    report_read_error: Option<&(dyn Fn(String) + Sync)>,
) -> Result<i32> {
    let mut state = ProcessState::default();

    let outcome = watch_for_changes(
        &mut state,
        directory,
        member,
        &app,
        ready,
        shutdown,
        report_read_error,
    )
    .await;

    stop(&mut state).await?;

    outcome
}

// support
async fn watch_for_changes(
    state: &mut ProcessState,
    directory: &Path,
    member: &Member,
    app: &Application,
    ready: watch::Receiver<bool>,
    shutdown: CancellationToken,
    report_read_error: Option<&(dyn Fn(String) + Sync)>,
) -> Result<i32> {
    let mut last_read_error = None;
    let mut tick = time::interval(Duration::from_millis(250));

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return Ok(0),
            _ = tick.tick() => (),
        }

        if let Some(status) = exit_status(state)? {
            return Ok(status);
        }

        if !*ready.borrow() {
            continue;
        }

        let change =
            changed_environment(directory, member, &app.prefix, state.revision.clone()).await;
        let (revision, environment) = match change {
            Ok(Some(change)) => change,
            Ok(None) => continue,
            Err(error) => {
                let Some(report) = report_read_error else {
                    return Err(error);
                };

                let message = format!("unable to prepare application environment: {error:#}");
                let is_new_error = last_read_error.as_ref() != Some(&message);
                if is_new_error {
                    report(message.clone());
                    last_read_error = Some(message);
                }
                continue;
            }
        };

        last_read_error = None;
        apply(state, app, revision, environment).await?;
    }
}

fn exit_status(state: &mut ProcessState) -> Result<Option<i32>> {
    let Some((child, _)) = &mut state.process else {
        return Ok(None);
    };

    let Some(status) = child.try_wait()? else {
        return Ok(None);
    };

    if let Some(code) = status.code() {
        return Ok(Some(code));
    }

    let killed_by_signal_code = 128 + status.signal().unwrap_or(0);
    Ok(Some(killed_by_signal_code))
}

async fn apply(
    state: &mut ProcessState,
    app: &Application,
    revision: PathBuf,
    environment: Environment,
) -> Result<()> {
    let environment_changed = state.environment.as_ref() != Some(&environment);
    if !environment_changed {
        state.revision = Some(revision);
        return Ok(());
    }

    stop(state).await?;

    let mut command = Command::new(&app.command[0]);
    command
        .args(&app.command[1..])
        .envs(&environment)
        .process_group(0)
        .kill_on_drop(true)
        .env_remove("VAULTEMORT_TOKEN");

    let child = command.spawn().context("unable to start application")?;
    let group = Pid::from_raw(child.id().context("missing child process id")? as i32);

    state.process = Some((child, group));
    state.environment = Some(environment);
    state.revision = Some(revision);
    Ok(())
}

async fn stop(state: &mut ProcessState) -> Result<()> {
    let Some((mut child, group)) = state.process.take() else {
        return Ok(());
    };

    signal_group(group, Signal::SIGTERM)?;
    let deadline = Instant::now() + Duration::from_secs(3);

    loop {
        child.try_wait()?;

        let group_exited = killpg(group, None) == Err(Errno::ESRCH);
        if group_exited {
            break;
        }

        if Instant::now() >= deadline {
            signal_group(group, Signal::SIGKILL)?;
            break;
        }

        time::sleep(Duration::from_millis(25)).await;
    }

    child.wait().await?;
    Ok(())
}

fn signal_group(group: Pid, signal: Signal) -> Result<()> {
    match killpg(group, signal) {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
