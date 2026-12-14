use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn cli(dir: &Path, env: &BTreeMap<String, String>, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .env_remove("VAULTEMORT_TOKEN")
        .envs(env)
        .arg("--uri")
        .arg(dir.join("vaultemort.json"))
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn identity(output: Output) -> BTreeMap<String, String> {
    fields(&success(output))
}

fn fields(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(|line| {
            let (name, value) = line.split_once('=').unwrap();
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

#[test]
fn mixed_publish_flags_preserve_order_and_get_preserves_bytes() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let root = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));
    let worker = identity(cli(dir, &root, &["generate-member-id"]));
    let worker_id = &worker["ID"];
    success(cli(
        dir,
        &root,
        &[
            "publish",
            "--no-confirm",
            "--set",
            "/app/KEY",
            "old",
            "--add-member",
            "/app/",
            worker_id,
            "--delete",
            "/app/KEY",
            "--set",
            "/app/KEY",
            "-final\n\n",
            "--remove-member",
            "/app/",
            worker_id,
            "--add-member",
            "/app/",
            worker_id,
        ],
    ));
    assert_eq!(
        success(cli(dir, &worker, &["get", "/app/KEY"])),
        "-final\n\n"
    );
    assert!(success(cli(dir, &root, &["members"])).contains(&format!("/app/ {worker_id}")));
    assert_eq!(success(cli(dir, &root, &["admins"])).trim(), root["ID"]);
    let denied = cli(dir, &worker, &["delete", "/app/KEY"]);
    assert_eq!(denied.status.code(), Some(2));
    assert!(denied.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&denied.stderr).contains(&worker["VAULTEMORT_TOKEN"]));
    let child = cli(
        dir,
        &root,
        &[
            "run",
            "/app/",
            "test -z \"${VAULTEMORT_TOKEN:-}\" && exit 17",
        ],
    );
    assert_eq!(child.status.code(), Some(17));
}

#[test]
fn publish_requires_confirmation_by_default_but_keeps_the_local_commit() {
    let dir = tempdir().unwrap();
    let root = identity(cli(dir.path(), &BTreeMap::new(), &["generate-admin"]));
    let result = cli(
        dir.path(),
        &root,
        &[
            "publish",
            "--check-timeout",
            "100ms",
            "--mdns",
            "false",
            "--dns",
            "false",
            "--relay",
            "disabled",
            "--set",
            "/KEY",
            "kept",
        ],
    );

    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("peer confirmation failed"), "{error}");
    assert_eq!(success(cli(dir.path(), &root, &["get", "/KEY"])), "kept");
}

#[test]
fn reports_the_broadcast_result_even_if_the_commit_succeeded() {
    let dir = tempdir().unwrap();
    let root = identity(cli(dir.path(), &BTreeMap::new(), &["generate-admin"]));
    let first = success(cli(dir.path(), &root, &["publish", "--no-confirm"]));
    assert!(first.starts_with("published "));

    let occupied = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = occupied.local_addr().unwrap().to_string();
    let failed = cli(
        dir.path(),
        &root,
        &[
            "--bind",
            &address,
            "publish",
            "--no-confirm",
            "--set",
            "/KEY",
            "kept",
        ],
    );
    assert_eq!(failed.status.code(), Some(1));
    assert!(failed.stdout.is_empty());
    let error = String::from_utf8(failed.stderr).unwrap();
    assert!(
        error.contains("committed ") && error.contains("broadcast failed"),
        "{error}"
    );
    assert_eq!(success(cli(dir.path(), &root, &["get", "/KEY"])), "kept");

    let registration = cli(
        dir.path(),
        &root,
        &["--bind", &address, "generate-member-id", "--add-to", "/"],
    );
    assert_eq!(registration.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&registration.stderr).contains("broadcast failed"));
    let output = String::from_utf8(registration.stdout).unwrap();
    let issued = fields(&output);
    assert_eq!(success(cli(dir.path(), &issued, &["get", "/KEY"])), "kept");
}

#[test]
fn shows_binary_version_help_and_rejects_an_unsupported_network_flag() {
    let dir = tempdir().unwrap();
    let env = BTreeMap::new();
    assert_eq!(
        success(cli(dir.path(), &env, &["--version"])).trim(),
        format!("vaultemort {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(success(cli(dir.path(), &env, &["--help"])).contains("EXAMPLES:"));
    let without_arguments = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .env("VAULTEMORT_URI", dir.path().join("vaultemort.json"))
        .output()
        .unwrap();
    let help = success(without_arguments);
    assert!(help.contains("Commands:") && help.contains("EXAMPLES:"));
    assert!(success(cli(dir.path(), &env, &["help", "agent"])).contains("--peers"));
    let unknown = cli(dir.path(), &env, &["agent", "--made-up"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("--made-up"));
}

#[test]
fn invalid_schedule_is_a_parameter_error_and_shutdown_preserves_the_shell_exit_status() {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    use std::time::{Duration, Instant};
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let root = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));
    let invalid = cli(
        dir,
        &root,
        &["agent", "--sync", "live", "--interval", "10s"],
    );
    assert_eq!(invalid.status.code(), Some(2));
    success(cli(dir, &root, &["publish", "--no-confirm"]));
    let mut child = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .envs(&root)
        .current_dir(dir)
        .args([
            "--uri",
            "vaultemort.json",
            "run",
            "/",
            "echo ready > ready; exec sleep 60",
        ])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dir.join("ready").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
    }
    kill(Pid::from_raw(child.id() as i32), Signal::SIGTERM).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(143));
}

#[test]
fn secrets_lists_sorted_readable_paths_without_values() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let root = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));
    let worker = identity(cli(dir, &root, &["generate-member-id"]));
    let worker_id = &worker["ID"];

    success(cli(
        dir,
        &root,
        &[
            "publish",
            "--no-confirm",
            "--set",
            "/other/SECRET",
            "hidden-value",
            "--set",
            "/app/Z_KEY",
            "z-value",
            "--set",
            "/app/A_KEY",
            "a-value",
            "--add-member",
            "/app/",
            worker_id,
        ],
    ));

    let admin_output = success(cli(dir, &root, &["secrets"]));
    assert_eq!(admin_output, "/app/A_KEY\n/app/Z_KEY\n/other/SECRET\n");

    let member_output = success(cli(dir, &worker, &["secrets"]));
    assert_eq!(member_output, "/app/A_KEY\n/app/Z_KEY\n");
}

#[test]
fn agent_reports_its_identity_and_get_syncs_before_reading() {
    use std::{
        io::{BufRead, BufReader},
        net::UdpSocket,
        process::Stdio,
        sync::mpsc,
        thread,
        time::Duration,
    };

    let dir = tempdir().unwrap();
    let seed_dir = dir.path().join("seed");
    let reader_dir = dir.path().join("reader");
    let offline = BTreeMap::from([
        ("VAULTEMORT_RELAY".to_owned(), "disabled".to_owned()),
        ("VAULTEMORT_DNS".to_owned(), "false".to_owned()),
        ("VAULTEMORT_MDNS".to_owned(), "false".to_owned()),
        ("VAULTEMORT_PROBE_PORT".to_owned(), "0".to_owned()),
    ]);
    let mut root = identity(cli(&seed_dir, &offline, &["generate-admin"]));
    root.extend(offline.clone());
    let mut worker = identity(cli(&seed_dir, &root, &["generate-member-id"]));
    worker.extend(offline);
    success(cli(
        &seed_dir,
        &root,
        &[
            "publish",
            "--no-confirm",
            "--set",
            "/app/KEY",
            "from-seed",
            "--add-member",
            "/app/",
            &worker["ID"],
        ],
    ));

    let port = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let bind = format!("127.0.0.1:{port}");
    let mut agent = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .envs(&root)
        .arg("--uri")
        .arg(seed_dir.join("vaultemort.json"))
        .args(["--bind", &bind, "agent"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (send_line, agent_lines) = mpsc::channel();
    let agent_stderr = BufReader::new(agent.stderr.take().unwrap());
    thread::spawn(move || {
        for line in agent_stderr.lines().map_while(Result::ok) {
            let _ = send_line.send(line);
        }
    });
    let agent_id_line = agent_lines.recv_timeout(Duration::from_secs(10));
    let agent_vault_line = agent_lines.recv_timeout(Duration::from_secs(10));

    let seed_peer = format!("{}@{bind}", root["ID"]);
    let read = cli(
        &reader_dir,
        &worker,
        &["--peers", &seed_peer, "get", "--sync", "/app/KEY"],
    );
    let empty = tempdir().unwrap();
    let memory = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .envs(&worker)
        .env("VAULTEMORT_URI", "memory://")
        .env("TMPDIR", dir.path().join("unavailable"))
        .current_dir(empty.path())
        .args(["--peers", &seed_peer, "get", "/app/KEY"])
        .output()
        .unwrap();
    agent.kill().unwrap();
    agent.wait().unwrap();

    let agent_vault_line = agent_vault_line.unwrap();
    assert_eq!(agent_id_line.unwrap(), format!("id: {}", root["ID"]));
    assert!(agent_vault_line.starts_with("vault: "));
    let reader_log = String::from_utf8_lossy(&read.stderr).into_owned();
    assert_eq!(success(read), "from-seed");
    assert_eq!(success(memory), "from-seed");
    assert_eq!(std::fs::read_dir(empty.path()).unwrap().count(), 0);
    assert!(reader_log.contains(&format!("id: {}", worker["ID"])));
    assert!(reader_log.contains(&agent_vault_line));
    assert!(reader_log.contains(&format!("synced with: {}", root["ID"])));
}

#[test]
fn get_sync_interrupted_by_a_signal_does_not_read_the_local_snapshot() {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        sync::mpsc,
        thread,
        time::Duration,
    };

    let dir = tempdir().unwrap();
    let dir = dir.path();
    let mut root = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));
    root.extend([
        ("VAULTEMORT_RELAY".to_owned(), "disabled".to_owned()),
        ("VAULTEMORT_DNS".to_owned(), "false".to_owned()),
        ("VAULTEMORT_MDNS".to_owned(), "false".to_owned()),
        ("VAULTEMORT_PROBE_PORT".to_owned(), "0".to_owned()),
    ]);
    success(cli(
        dir,
        &root,
        &["publish", "--no-confirm", "--set", "/app/KEY", "local"],
    ));
    let unreachable_peer = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));

    let mut reader = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .envs(&root)
        .arg("--uri")
        .arg(dir.join("vaultemort.json"))
        .args([
            "--peers",
            &unreachable_peer["ID"],
            "--check-timeout",
            "60s",
            "get",
            "--sync",
            "/app/KEY",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (send_line, reader_lines) = mpsc::channel();
    let reader_stderr = BufReader::new(reader.stderr.take().unwrap());
    thread::spawn(move || {
        for line in reader_stderr.lines().map_while(Result::ok) {
            let _ = send_line.send(line);
        }
    });
    let first_line = reader_lines.recv_timeout(Duration::from_secs(10));

    kill(Pid::from_raw(reader.id() as i32), Signal::SIGTERM).unwrap();
    let output = reader.wait_with_output().unwrap();

    assert!(first_line.unwrap().starts_with("id: "));
    assert_eq!(output.status.code(), Some(143));
    assert!(output.stdout.is_empty());
}

#[test]
fn memory_commands_require_an_existing_peer_but_identity_generation_stays_local() {
    let dir = tempdir().unwrap();
    let memory = |env: &BTreeMap<String, String>, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vaultemort"))
            .env_remove("VAULTEMORT_TOKEN")
            .envs(env)
            .current_dir(dir.path())
            .args([
                "--uri",
                "memory://",
                "--mdns=false",
                "--relay=disabled",
                "--dns=false",
                "--probe-port=0",
                "--check-timeout=100ms",
            ])
            .args(args)
            .output()
            .unwrap()
    };
    let root = identity(memory(&BTreeMap::new(), &["generate-admin"]));
    let worker = identity(memory(&root, &["generate-member-id"]));
    assert_ne!(root["ID"], worker["ID"]);

    let unconfirmed = memory(&root, &["publish", "--no-confirm"]);
    assert_eq!(unconfirmed.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unconfirmed.stderr).contains("--no-confirm"));

    for command in ["publish", "agent", "sync"] {
        let offline = memory(&root, &[command]);

        assert_eq!(offline.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&offline.stderr).contains("cannot initialize"));
    }

    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn named_vault_files_in_one_directory_have_independent_state() {
    let dir = tempdir().unwrap();
    let work = identity(cli(dir.path(), &BTreeMap::new(), &["generate-admin"]));
    let personal = identity(cli(dir.path(), &BTreeMap::new(), &["generate-admin"]));
    let personal_file = dir.path().join("personal vault.json");
    let uri = url::Url::from_file_path(&personal_file).unwrap();
    let command = |token: &BTreeMap<String, String>, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vaultemort"))
            .current_dir(dir.path())
            .envs(token)
            .env("VAULTEMORT_URI", uri.as_str())
            .args(args)
            .output()
            .unwrap()
    };

    success(command(
        &personal,
        &["publish", "--no-confirm", "--set", "/KEY", "personal"],
    ));
    success(command(
        &work,
        &[
            "--uri",
            "work.json",
            "publish",
            "--no-confirm",
            "--set",
            "/KEY",
            "work",
        ],
    ));

    assert!(personal_file.is_file());
    assert!(dir.path().join("work.json").is_file());
    assert_eq!(
        success(command(&work, &["--uri", "./work.json", "get", "/KEY"])),
        "work"
    );
    assert_eq!(success(command(&personal, &["get", "/KEY"])), "personal");
    assert_eq!(command(&work, &["get", "/KEY"]).status.code(), Some(2));
}

#[test]
fn get_without_sync_waiting_for_the_replica_lock_is_terminated_by_a_signal() {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    use std::{fs::File, os::unix::process::ExitStatusExt, thread, time::Duration};

    let dir = tempdir().unwrap();
    let dir = dir.path();
    let root = identity(cli(dir, &BTreeMap::new(), &["generate-admin"]));
    success(cli(
        dir,
        &root,
        &["publish", "--no-confirm", "--set", "/app/KEY", "local"],
    ));

    #[cfg(any(target_os = "linux", target_os = "android"))]
    let _replica_lock = {
        use nix::{
            fcntl::{FcntlArg, fcntl},
            libc,
        };

        let file = File::options()
            .write(true)
            .open(dir.join("vaultemort.json.lock"))
            .unwrap();
        let transaction = libc::flock {
            l_type: libc::F_WRLCK as _,
            l_whence: libc::SEEK_SET as _,
            l_start: 0,
            l_len: 1,
            l_pid: 0,
        };
        fcntl(&file, FcntlArg::F_OFD_SETLK(&transaction)).unwrap();
        file
    };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let _replica_lock = {
        let directory = File::open(dir).unwrap();
        directory.lock().unwrap();
        directory
    };

    let mut reader = Command::new(env!("CARGO_BIN_EXE_vaultemort"))
        .envs(&root)
        .arg("--uri")
        .arg(dir.join("vaultemort.json"))
        .args(["get", "/app/KEY"])
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(500));
    assert!(reader.try_wait().unwrap().is_none());

    kill(Pid::from_raw(reader.id() as i32), Signal::SIGTERM).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while reader.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    reader.kill().ok();
    let status = reader.wait().unwrap();

    assert_eq!(status.signal(), Some(Signal::SIGTERM as i32));
}
