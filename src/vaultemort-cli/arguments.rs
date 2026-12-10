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

const EXAMPLES: &str = "\
ENVIRONMENT:
  VAULTEMORT_TOKEN          Node token (<root_id>[.<peer_id>...].<mesh_topic_id>.<secret_key>)
  VAULTEMORT_DIR            Local replica directory (default: /var/lib/vaultemort)
  VAULTEMORT_PEERS          Comma-separated peers (<ID>, <ID@IP:port>, <IP>, or <IP:port>)

EXAMPLES:
  # 1. Root: create root identity, initialize vault, enroll a rotatable admin
  vaultemort generate-admin
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort publish
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort generate-admin
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort add-admin <ADMIN_ID>

  # 2. Admin: publish secrets and create a member granted access to /app/
  VAULTEMORT_TOKEN=<ADMIN_TOKEN> vaultemort publish --set /app/DB_URL postgres://...
  VAULTEMORT_TOKEN=<ADMIN_TOKEN> vaultemort generate-member-id --add-to /app/

  # 3. Member: sync live and supervise an application (restarts when secrets change)
  VAULTEMORT_TOKEN=<MEMBER_TOKEN> vaultemort agent /app/ -- ./my-app

  # 4. CI / GitHub Actions: one-shot sync and read a single secret
  VAULTEMORT_TOKEN=<MEMBER_TOKEN> vaultemort get --sync --peers <SEED_ID> /app/DB_URL";

#[derive(Parser)]
#[command(
    name = "vaultemort",
    version,
    about = "Distribute Ed25519-signed, age-encrypted application secrets over Iroh",
    after_help = "Run 'vaultemort help' or 'vaultemort help <COMMAND>' for detailed usage and examples.",
    after_long_help = EXAMPLES
)]
pub(super) struct Cli {
    /// Local replica directory for vaultemort.json and .vaultemort state.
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
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub(super) enum Command {
    /// Generate a root identity (no token) or a delegated admin identity (with token).
    #[command(after_help = "\
Examples:
  vaultemort generate-admin
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort generate-admin")]
    GenerateAdmin,

    /// Generate a node identity sharing the configured root and mesh topic.
    #[command(after_help = "\
Examples:
  vaultemort generate-member-id
  vaultemort generate-member-id --add-to /app/")]
    GenerateMemberId {
        /// Grant the newly generated member read access to this prefix in one step.
        #[arg(long, value_name = "PREFIX")]
        add_to: Option<String>,
    },

    /// List authorized admin node IDs.
    Admins,

    /// Enroll a delegated admin node ID (requires the pinned root token).
    #[command(after_help = "Example:\n  vaultemort add-admin <ADMIN_ID>")]
    AddAdmin { id: String },

    /// Revoke a delegated admin node ID and re-encrypt secrets (requires root token).
    #[command(after_help = "Example:\n  vaultemort remove-admin <ADMIN_ID>")]
    RemoveAdmin { id: String },

    /// List member read grants by prefix.
    Members,

    /// Grant a member node ID read access to a secret path prefix.
    #[command(after_help = "Example:\n  vaultemort add-member /app/ <MEMBER_ID>")]
    AddMember { prefix: String, id: String },

    /// Revoke a member's read grant and re-encrypt affected secrets.
    #[command(after_help = "Example:\n  vaultemort remove-member /app/ <MEMBER_ID>")]
    RemoveMember { prefix: String, id: String },

    /// Apply changes in argument order, commit the signed vault, and broadcast it.
    #[command(after_help = "\
Examples:
  vaultemort publish
  vaultemort publish --set /app/DB_URL postgres://... --add-member /app/ <MEMBER_ID>
  vaultemort publish --set /app/API_KEY new-value --delete /app/OLD_KEY")]
    Publish(PublishOptions),

    /// Delete a secret path, commit the signed vault, and broadcast it.
    #[command(after_help = "Example:\n  vaultemort delete /app/OLD_KEY")]
    Delete { path: String },

    /// List readable secret paths from the local snapshot.
    #[command(after_help = "Example:\n  vaultemort secrets")]
    Secrets,

    /// Write the exact decrypted secret bytes from the local snapshot to stdout.
    #[command(after_help = "\
Examples:
  vaultemort get /app/DB_URL
  vaultemort get --sync --peers <SEED_ID> /app/DB_URL")]
    Get {
        /// Synchronize the local replica once with a peer before reading.
        #[arg(long)]
        sync: bool,
        path: String,
    },

    /// Run a shell command with readable secrets as env vars, restarting on local changes.
    #[command(after_help = "Example:\n  vaultemort run /app/ 'exec ./my-app'")]
    Run {
        prefix: String,
        shell_command: String,
    },

    /// Synchronize the replica over Iroh; optionally supervise an application after peer sync.
    #[command(after_help = "\
Examples:
  vaultemort agent
  vaultemort agent /app/ -- ./my-app
  vaultemort agent --sync interval --interval 5m /app/ -- ./my-app
  vaultemort agent --peers 10.0.0.5,10.0.0.6 /app/ -- ./my-app")]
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
    #[command(after_help = "\
Examples:
  vaultemort sync --peers <SEED_ID>
  VAULTEMORT_PEERS=<SEED_ID> vaultemort sync && vaultemort get /app/DB_URL")]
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
    /// Relay mode: default, staging, disabled, or a custom relay URL.
    #[arg(long = "relay", global = true, env = "VAULTEMORT_RELAY", default_value = "default", value_parser = relay_mode)]
    relay: RelayMode,
    /// Enable or disable local LAN mDNS peer discovery.
    #[arg(long = "mdns", global = true, env = "VAULTEMORT_MDNS", default_value_t = true, action = ArgAction::Set)]
    mdns: bool,
    /// Enable or disable Iroh DNS/Pkarr endpoint lookup.
    #[arg(long = "dns", global = true, env = "VAULTEMORT_DNS", default_value_t = true, action = ArgAction::Set)]
    dns: bool,
    /// Bootstrap peer: <ID>, <ID@IP:port>, <IP>, or <IP:port> (repeatable or comma-separated).
    #[arg(long = "peers", global = true, env = "VAULTEMORT_PEERS", value_delimiter = ',', value_parser = parse_peer)]
    peers: Vec<PeerTarget>,
    /// UDP port for dynamic IP peer probing (0 disables listening).
    #[arg(long = "probe-port", global = true, env = "VAULTEMORT_PROBE_PORT", default_value_t = DEFAULT_PROBE_PORT)]
    probe_port: u16,
    /// Deadline for one-shot sync, interval checks, and broadcast handoff (e.g. 500ms, 20s, 5m).
    #[arg(long = "check-timeout", global = true, env = "VAULTEMORT_CHECK_TIMEOUT", default_value = "20s", value_parser = parse_duration)]
    check_timeout: Duration,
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

#[derive(Clone)]
enum PeerTarget {
    Endpoint(EndpointAddr),
    Probe(IpAddr, Option<u16>),
}

pub(super) fn network_config(options: NetworkOptions) -> NetworkConfig {
    let mut peers = Vec::new();
    let mut probe_peers = Vec::new();

    for target in options.peers {
        match target {
            PeerTarget::Endpoint(addr) => peers.push(addr),
            PeerTarget::Probe(ip, port) => {
                let port = port.unwrap_or(options.probe_port);
                if port != 0 {
                    probe_peers.push(SocketAddr::new(ip, port));
                }
            }
        }
    }

    NetworkConfig {
        bind: options.bind,
        relay: options.relay,
        mdns: options.mdns,
        dns: options.dns,
        peers,
        probe_peers,
        probe_port: options.probe_port,
        check_timeout: options.check_timeout,
    }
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

// support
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

    let duration = Duration::from_millis(millis);
    Ok(duration)
}

fn parse_peer(value: &str) -> Result<PeerTarget, String> {
    let trimmed = value.trim();
    if let Some((id, socket)) = trimmed.split_once('@') {
        let id: EndpointId = id.parse().map_err(|_| "invalid iroh endpoint ID")?;
        let address: SocketAddr = socket.parse().map_err(|_| "expected IP:port after @")?;
        let target = PeerTarget::Endpoint(EndpointAddr::new(id).with_ip_addr(address));
        return Ok(target);
    }

    if let Ok(id) = trimmed.parse::<EndpointId>() {
        let target = PeerTarget::Endpoint(EndpointAddr::new(id));
        return Ok(target);
    }

    if let Ok(addr) = trimmed.parse::<SocketAddr>() {
        let target = PeerTarget::Probe(addr.ip(), Some(addr.port()));
        return Ok(target);
    }

    let bare = trimmed.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        let target = PeerTarget::Probe(ip, None);
        return Ok(target);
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
            let mode = RelayMode::custom([relay]);
            Ok(mode)
        }
    }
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
