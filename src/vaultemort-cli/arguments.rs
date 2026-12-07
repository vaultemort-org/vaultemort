use clap::{ArgAction, ArgMatches, Args, Parser, Subcommand, ValueEnum};
use std::{
    ffi::OsString,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    time::Duration,
};
use vaultemort::{
    DEFAULT_PROBE_PORT,
    usecases::{
        publish_vault::Operation,
        start_agent::{EndpointAddr, EndpointId, NetworkConfig, RelayMode},
    },
};

#[derive(Parser)]
#[command(
    name = "vaultemort",
    version,
    about = "Distribute signed, age-encrypted application secrets over Iroh"
)]
pub(super) struct Cli {
    #[arg(
        long,
        global = true,
        env = "VAULTEMORT_DIR",
        default_value = "/var/lib/vaultemort"
    )]
    pub dir: PathBuf,
    #[command(flatten)]
    pub network: NetworkOptions,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub(super) enum Command {
    /// Generate a root identity (no token) or a delegated admin identity (with token).
    GenerateAdminId,
    /// Generate a node identity sharing the configured root and mesh topic.
    GenerateMemberId {
        #[arg(long)]
        add_to: Option<String>,
    },
    /// List authorized admin node IDs.
    Admins,
    AddAdmin {
        id: String,
    },
    RemoveAdmin {
        id: String,
    },
    /// List read grants by prefix.
    Members,
    AddMember {
        prefix: String,
        id: String,
    },
    RemoveMember {
        prefix: String,
        id: String,
    },
    /// Apply changes in argument order, commit the signed vault, and broadcast it.
    Publish(PublishOptions),
    Delete {
        path: String,
    },
    /// Write the exact decrypted value from the local snapshot to stdout.
    Get {
        path: String,
    },
    /// Run a shell command with the readable environment, watching local changes.
    Run {
        prefix: String,
        shell_command: String,
    },
    /// Synchronize the replica; optionally supervise an application after peer sync.
    Agent {
        #[arg(long, value_enum, env = "VAULTEMORT_SYNC", default_value = "live")]
        sync: Mode,
        #[arg(long, env = "VAULTEMORT_INTERVAL", value_parser = parse_duration)]
        interval: Option<Duration>,
        prefix: Option<String>,
        #[arg(last = true)]
        command: Vec<OsString>,
    },
    /// Synchronize the local replica once with a peer and exit.
    Sync,
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Mode {
    Live,
    Interval,
}

#[derive(Args)]
pub(super) struct NetworkOptions {
    /// Bind only these IP:port addresses (repeatable or comma-separated via VAULTEMORT_BIND).
    #[arg(
        long = "bind",
        global = true,
        env = "VAULTEMORT_BIND",
        value_delimiter = ','
    )]
    bind: Vec<SocketAddr>,
    /// Use default, staging, disabled, or a custom relay URL.
    #[arg(long = "relay", global = true, env = "VAULTEMORT_RELAY", default_value = "default", value_parser = relay_mode)]
    relay: RelayMode,
    #[arg(long = "mdns", global = true, env = "VAULTEMORT_MDNS", default_value_t = true, action = ArgAction::Set)]
    mdns: bool,
    #[arg(long = "dns", global = true, env = "VAULTEMORT_DNS", default_value_t = true, action = ArgAction::Set)]
    dns: bool,
    /// Bootstrap peer: <ID>, <ID@IP:port>, <IP>, or <IP:port> (repeatable or comma-separated via VAULTEMORT_PEERS).
    #[arg(long = "peers", global = true, env = "VAULTEMORT_PEERS", value_delimiter = ',', value_parser = parse_peer)]
    peers: Vec<PeerTarget>,
    /// UDP port for dynamic IP peer probing (0 disables listening).
    #[arg(long = "probe-port", global = true, env = "VAULTEMORT_PROBE_PORT", default_value_t = DEFAULT_PROBE_PORT)]
    probe_port: u16,
    #[arg(long = "check-timeout", global = true, env = "VAULTEMORT_CHECK_TIMEOUT", default_value = "20s", value_parser = parse_duration)]
    check_timeout: Duration,
}

#[derive(Clone)]
enum PeerTarget {
    Endpoint(EndpointAddr),
    Probe(IpAddr, Option<u16>),
}

impl From<NetworkOptions> for NetworkConfig {
    fn from(value: NetworkOptions) -> Self {
        let mut peers = Vec::new();
        let mut probe_peers = Vec::new();

        for target in value.peers {
            match target {
                PeerTarget::Endpoint(addr) => peers.push(addr),
                PeerTarget::Probe(ip, port) => {
                    let port = port.unwrap_or(value.probe_port);
                    if port != 0 {
                        probe_peers.push(SocketAddr::new(ip, port));
                    }
                }
            }
        }

        Self {
            bind: value.bind,
            relay: value.relay,
            mdns: value.mdns,
            dns: value.dns,
            peers,
            probe_peers,
            probe_port: value.probe_port,
            check_timeout: value.check_timeout,
        }
    }
}

fn parse_duration(value: &str) -> Result<Duration, String> {
    let trimmed = value.trim();
    let (digits, unit) = [
        ("ms", 1u64),
        ("s", 1_000),
        ("m", 60_000),
        ("h", 3_600_000),
        ("d", 86_400_000),
    ]
    .into_iter()
    .find_map(|(suffix, multiplier)| Some((trimmed.strip_suffix(suffix)?, multiplier)))
    .ok_or_else(|| "expected a duration like 500ms, 20s, 5m, 1h, or 1d".to_owned())?;

    let amount: u64 = digits
        .parse()
        .map_err(|_| "expected a positive duration like 500ms, 20s, 5m, 1h, or 1d")?;
    let millis = amount
        .checked_mul(unit)
        .ok_or_else(|| "duration is too large".to_owned())?;

    Ok(Duration::from_millis(millis))
}

fn parse_peer(value: &str) -> Result<PeerTarget, String> {
    let trimmed = value.trim();
    if let Some((id, socket)) = trimmed.split_once('@') {
        let id: EndpointId = id.parse().map_err(|_| "invalid iroh endpoint ID")?;
        let address: SocketAddr = socket.parse().map_err(|_| "expected IP:port after @")?;
        return Ok(PeerTarget::Endpoint(
            EndpointAddr::new(id).with_ip_addr(address),
        ));
    }

    if let Ok(id) = trimmed.parse::<EndpointId>() {
        return Ok(PeerTarget::Endpoint(EndpointAddr::new(id)));
    }

    if let Ok(addr) = trimmed.parse::<SocketAddr>() {
        return Ok(PeerTarget::Probe(addr.ip(), Some(addr.port())));
    }

    let bare = trimmed.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return Ok(PeerTarget::Probe(ip, None));
    }

    Err("expected <ID>, <ID@IP:port>, <IP>, or <IP:port>".to_owned())
}

fn relay_mode(value: &str) -> Result<RelayMode, String> {
    match value {
        "default" => Ok(RelayMode::Default),
        "disabled" => Ok(RelayMode::Disabled),
        "staging" => Ok(RelayMode::Staging),
        url => {
            let relay = url
                .parse()
                .map_err(|_| "expected default, disabled, staging, or a relay URL")?;
            Ok(RelayMode::custom([relay]))
        }
    }
}

#[derive(Args)]
pub(super) struct PublishOptions {
    #[arg(long, num_args = 2, value_names = ["PATH", "VALUE"], allow_hyphen_values = true)]
    set: Vec<String>,
    #[arg(long, value_name = "PATH")]
    delete: Vec<String>,
    #[arg(long, num_args = 2, value_names = ["PREFIX", "ID"])]
    add_member: Vec<String>,
    #[arg(long, num_args = 2, value_names = ["PREFIX", "ID"])]
    remove_member: Vec<String>,
}

pub(super) fn ordered_operations(matches: &ArgMatches) -> Vec<Operation> {
    let mut changes = Vec::new();
    add_pairs(matches, "set", Operation::Set, &mut changes);
    add_pairs(matches, "add_member", Operation::AddMember, &mut changes);
    add_pairs(
        matches,
        "remove_member",
        Operation::RemoveMember,
        &mut changes,
    );

    if let Some(paths) = matches.get_many::<String>("delete") {
        let positions = matches
            .indices_of("delete")
            .expect("clap indexes each value");
        for (position, path) in positions.zip(paths) {
            changes.push((position, Operation::Delete(path.clone())));
        }
    }

    changes.sort_by_key(|(position, _)| *position);
    changes
        .into_iter()
        .map(|(_, operation)| operation)
        .collect()
}

fn add_pairs(
    matches: &ArgMatches,
    flag: &str,
    operation: fn(String, String) -> Operation,
    changes: &mut Vec<(usize, Operation)>,
) {
    let Some(pairs) = matches.get_occurrences::<String>(flag) else {
        return;
    };

    let positions = matches.indices_of(flag).expect("clap indexes each value");
    // Clap indexes both values. The first position locates the pair among the other flags.
    for (position, mut pair) in positions.step_by(2).zip(pairs) {
        let path = pair.next().expect("clap requires a path").clone();
        let value = pair.next().expect("clap requires a value").clone();
        changes.push((position, operation(path, value)));
    }
}
