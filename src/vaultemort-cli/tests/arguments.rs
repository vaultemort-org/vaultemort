use crate::arguments::{Cli, Command, ordered_operations};
use clap::{CommandFactory, Parser};
use std::time::Duration;
use vaultemort::usecases::publish_vault::Operation;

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
    let operations = ordered_operations(publish);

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
    let network: vaultemort::usecases::start_agent::NetworkConfig = parsed.network.into();
    assert_eq!(network.check_timeout, Duration::from_millis(500));
    assert!(matches!(
        parsed.command,
        Command::Agent {
            interval: Some(d),
            ..
        } if d == Duration::from_secs(120)
    ));

    for invalid in ["10", "5x", "-1s", ""] {
        assert!(Cli::try_parse_from(["vaultemort", "--check-timeout", invalid, "admins"]).is_err());
    }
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
    let network: vaultemort::usecases::start_agent::NetworkConfig = parsed.network.into();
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
