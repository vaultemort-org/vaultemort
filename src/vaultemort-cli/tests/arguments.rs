use crate::arguments::{
    Cli, Command, RunMode, network_config, publish_operations_in_argument_order,
};
use clap::{CommandFactory, Parser};
use std::time::Duration;
use vaultemort::{Storage, usecases::publish_vault::Operation};

#[test]
fn keeps_the_position_of_every_operation_in_a_mixed_publish_command() {
    let matches = Cli::command()
        .try_get_matches_from([
            "vaultemort",
            "publish",
            "--set",
            "/app/A",
            "first",
            "--delete",
            "/app/B",
            "--add-member",
            "/app/",
            "reader",
            "--mdns=false",
            "--set",
            "/app/C",
            "--delete",
            "--remove-member",
            "/app/",
            "reader",
        ])
        .unwrap();
    let publish = matches.subcommand_matches("publish").unwrap();
    let operations = publish_operations_in_argument_order(publish);

    assert!(matches!(operations.as_slice(), [
        Operation::Set(_, first),
        Operation::Delete(_),
        Operation::AddMember(_, _),
        Operation::Set(_, last),
        Operation::RemoveMember(_, _),
    ] if first == "first" && last == "--delete"));
}

#[test]
fn parses_simple_duration_units_and_rejects_invalid_ones() {
    let parsed = Cli::try_parse_from([
        "vaultemort",
        "--check-timeout",
        "500ms",
        "agent",
        "--sync",
        "interval",
        "--interval",
        "2m",
    ])
    .unwrap();
    let network = network_config(parsed.network);
    assert_eq!(network.check_timeout, Duration::from_millis(500));
    assert!(matches!(
        parsed.command,
        Some(Command::Agent {
            interval: Some(d),
            ..
        }) if d == Duration::from_secs(120)
    ));

    for invalid in ["10", "5x", "-1s", ""] {
        assert!(Cli::try_parse_from(["vaultemort", "--check-timeout", invalid, "admins"]).is_err());
    }
}

#[test]
fn disables_mdns_by_default_and_enables_it_with_flag() {
    let default_cli = Cli::try_parse_from(["vaultemort", "sync"]).unwrap();
    assert!(!network_config(default_cli.network).mdns);

    let explicit_true = Cli::try_parse_from(["vaultemort", "--mdns=true", "sync"]).unwrap();
    assert!(network_config(explicit_true.network).mdns);

    let explicit_false = Cli::try_parse_from(["vaultemort", "--mdns", "false", "sync"]).unwrap();
    assert!(!network_config(explicit_false.network).mdns);
}

#[test]
fn parses_endpoint_and_ip_probe_peers_with_default_and_explicit_ports() {
    let parsed = Cli::try_parse_from([
        "vaultemort",
        "--probe-port",
        "12345",
        "--peers",
        "10.0.0.5",
        "--peers",
        "fdaa::1",
        "--peers",
        "[fdaa::2]:9999",
        "sync",
    ])
    .unwrap();
    let network = network_config(parsed.network);
    assert_eq!(network.probe_port, 12345);
    assert!(network.peers.is_empty());
    assert_eq!(
        network.probe_peers,
        vec![
            "10.0.0.5:12345".parse().unwrap(),
            "[fdaa::1]:12345".parse().unwrap(),
            "[fdaa::2]:9999".parse().unwrap(),
        ]
    );
}

#[test]
fn decodes_a_local_file_uri() {
    let cli = Cli::try_parse_from([
        "vaultemort",
        "--uri",
        "file:///home/fred/my%20vault.json",
        "agent",
    ])
    .unwrap();

    let Storage::File(path) = cli.storage else {
        panic!("expected file storage")
    };
    assert_eq!(path, std::path::Path::new("/home/fred/my vault.json"));
}

#[test]
fn accepts_a_colon_in_a_local_filename() {
    let cli = Cli::try_parse_from(["vaultemort", "--uri", "vault-12:00.json", "agent"]).unwrap();

    assert!(
        matches!(cli.storage, Storage::File(path) if path == std::path::Path::new("vault-12:00.json"))
    );
}

#[test]
fn selects_memory_after_the_subcommand() {
    let cli = Cli::try_parse_from(["vaultemort", "agent", "--uri", "memory://"]).unwrap();

    assert!(matches!(cli.storage, Storage::Memory(_)));
}

#[test]
fn rejects_remote_ambiguous_and_unknown_storage_locations() {
    for uri in [
        "",
        "file://darkstar/home/fred/vault.json",
        "file:///tmp/",
        "./directory/",
        "./work.json/.",
        "file:///tmp/work.json/.",
        ".",
        "file://:memory:",
        "file:///tmp/vault?mode=memory",
        "file:///tmp/vault#fragment",
        "memory://shared",
        "memory:/",
        "s3://bucket/vault",
        "//server/vault",
    ] {
        let result = Cli::try_parse_from(["vaultemort", "--uri", uri, "agent"]);

        assert!(result.is_err(), "accepted {uri}");
    }
}

#[test]
fn parses_run_sync_modes() {
    let default_run =
        Cli::try_parse_from(["vaultemort", "run", "/app/", "--", "./my-app"]).unwrap();
    assert!(matches!(
        default_run.command,
        Some(Command::Run {
            mode: RunMode::Live,
            interval: None,
            path,
            command,
        }) if path == "/app/" && command == ["./my-app"]
    ));

    let interval_run = Cli::try_parse_from([
        "vaultemort",
        "run",
        "--sync",
        "interval",
        "--interval",
        "2m",
        "/app/",
        "--",
        "./my-app",
        "--port",
        "8080",
    ])
    .unwrap();
    assert!(matches!(
        interval_run.command,
        Some(Command::Run {
            mode: RunMode::Interval,
            interval: Some(d),
            path,
            command,
        }) if d == Duration::from_secs(120)
            && path == "/app/"
            && command == ["./my-app", "--port", "8080"]
    ));

    let local_run = Cli::try_parse_from([
        "vaultemort",
        "run",
        "--sync",
        "local",
        "/app/",
        "--",
        "./my-app",
    ])
    .unwrap();
    assert!(matches!(
        local_run.command,
        Some(Command::Run {
            mode: RunMode::Local,
            interval: None,
            path,
            command,
        }) if path == "/app/" && command == ["./my-app"]
    ));

    assert!(Cli::try_parse_from(["vaultemort", "run", "/app/"]).is_err());
}

#[test]
fn rejects_application_args_on_agent() {
    assert!(Cli::try_parse_from(["vaultemort", "agent", "/app/", "--", "./my-app"]).is_err());
}
