use super::*;

const EXAMPLES: &str = "\
ENVIRONMENT:
  VAULTEMORT_TOKEN          Node token (<root_id>[.<peer_id>...].<mesh_topic_id>.<secret_key>)
  VAULTEMORT_URI            Replica storage (default: file:///var/lib/vaultemort/vaultemort.json)
  VAULTEMORT_PEERS          Comma-separated peers (<ID>, <ID@IP:port>, <IP>, or <IP:port>)

EXAMPLES:
  # 1. Root: create root identity, initialize vault, enroll a rotatable admin
  vaultemort generate-admin
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort publish --no-confirm
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort generate-admin
  VAULTEMORT_TOKEN=<ROOT_TOKEN> vaultemort add-admin <ADMIN_ID>

  # 2. Admin: publish secrets and create a member granted access to /app/
  VAULTEMORT_TOKEN=<ADMIN_TOKEN> vaultemort publish --set /app/DB_URL postgres://...
  VAULTEMORT_TOKEN=<ADMIN_TOKEN> vaultemort generate-member-id --add-to /app/

  # 3. Member: sync live and supervise an application (restarts when secrets change)
  VAULTEMORT_TOKEN=<MEMBER_TOKEN> vaultemort run /app/ -- ./my-app

  # 4. CI / GitHub Actions: read a secret without saving a replica
  VAULTEMORT_TOKEN=<MEMBER_TOKEN> vaultemort --uri memory:// get --peers <SEED_ID> /app/DB_URL";

#[derive(Parser)]
#[command(
    name = "vaultemort",
    version,
    about = "Distribute Ed25519-signed, age-encrypted application secrets over Iroh",
    after_help = "Run 'vaultemort help' or 'vaultemort help <COMMAND>' for detailed usage and examples.",
    after_long_help = EXAMPLES
)]
pub(super) struct Cli {
    /// Replica storage: memory://, a local file:/// URI, or a path to a vault file.
    /// Memory mode synchronizes with an existing peer and requires confirmation for changes.
    #[arg(
        long = "uri",
        global = true,
        env = "VAULTEMORT_URI",
        default_value = "file:///var/lib/vaultemort/vaultemort.json",
        value_parser = Storage::from_uri
    )]
    pub storage: Storage,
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
        /// Grant the newly generated member read access to this directory path in one step.
        #[arg(long, value_name = "PATH")]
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

    /// List member read grants by path.
    Members,

    /// Grant a member node ID read access to a directory path.
    #[command(after_help = "Example:\n  vaultemort add-member /app/ <MEMBER_ID>")]
    AddMember { path: String, id: String },

    /// Revoke a member's read grant and re-encrypt affected secrets.
    #[command(after_help = "Example:\n  vaultemort remove-member /app/ <MEMBER_ID>")]
    RemoveMember { path: String, id: String },

    /// Apply changes in order, commit the signed vault locally, and wait for a peer to confirm it.
    #[command(after_help = "\
Examples:
  vaultemort publish --no-confirm
  vaultemort publish --set /app/DB_URL postgres://... --add-member /app/ <MEMBER_ID>
  vaultemort publish --set /app/API_KEY new-value --delete /app/OLD_KEY")]
    Publish(PublishOptions),

    /// Delete a secret path, commit the signed vault, and broadcast it.
    #[command(after_help = "Example:\n  vaultemort delete /app/OLD_KEY")]
    Delete { path: String },

    /// List readable secret paths.
    #[command(after_help = "Example:\n  vaultemort secrets")]
    Secrets,

    /// Write the exact decrypted secret bytes to stdout.
    #[command(after_help = "\
Examples:
  vaultemort get /app/DB_URL
  vaultemort get --sync --peers <SEED_ID> /app/DB_URL")]
    Get {
        /// Synchronize the local replica once with a peer before reading.
        #[arg(long = "sync")]
        refresh: bool,
        path: String,
    },

    /// Supervise an application with readable secrets as env vars, restarting on changes.
    #[command(after_help = "\
Examples:
  vaultemort run /app/ -- ./my-app
  vaultemort run --sync interval --interval 5m /app/ -- ./my-app
  vaultemort run --sync local /app/ -- ./my-app
  vaultemort run --peers 10.0.0.5,10.0.0.6 /app/ -- ./my-app")]
    Run {
        #[arg(
            long = "sync",
            value_enum,
            env = "VAULTEMORT_SYNC",
            default_value = "live"
        )]
        mode: RunMode,
        #[arg(long, env = "VAULTEMORT_INTERVAL", value_parser = parse_duration)]
        interval: Option<Duration>,
        path: String,
        #[arg(last = true, required = true)]
        command: Vec<OsString>,
    },

    /// Synchronize the replica over Iroh without supervising an application.
    #[command(after_help = "\
Examples:
  vaultemort agent
  vaultemort agent --sync interval --interval 5m
  vaultemort agent --peers 10.0.0.5,10.0.0.6")]
    Agent {
        #[arg(
            long = "sync",
            value_enum,
            env = "VAULTEMORT_SYNC",
            default_value = "live"
        )]
        mode: Mode,
        #[arg(long, env = "VAULTEMORT_INTERVAL", value_parser = parse_duration)]
        interval: Option<Duration>,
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

impl From<Mode> for SyncMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Live => SyncMode::Live,
            Mode::Interval => SyncMode::Interval,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum RunMode {
    Live,
    Interval,
    Local,
}

#[derive(Args)]
pub(super) struct NetworkOptions {
    /// Bind only these IP:port addresses (repeatable or comma-separated via VAULTEMORT_BIND).
    #[arg(long, global = true, env = "VAULTEMORT_BIND", value_delimiter = ',')]
    bind: Vec<SocketAddr>,
    /// Relay mode: default, staging, disabled, or a custom relay URL.
    #[arg(long, global = true, env = "VAULTEMORT_RELAY", default_value = "default", value_parser = relay_mode)]
    relay: RelayMode,
    /// Enable or disable local LAN mDNS peer discovery.
    #[arg(long, global = true, env = "VAULTEMORT_MDNS", default_value_t = false, action = ArgAction::Set)]
    mdns: bool,
    /// Enable or disable Iroh DNS/Pkarr endpoint lookup.
    #[arg(long, global = true, env = "VAULTEMORT_DNS", default_value_t = true, action = ArgAction::Set)]
    dns: bool,
    /// Bootstrap peer: <ID>, <ID@IP:port>, <IP>, or <IP:port> (repeatable or comma-separated).
    #[arg(long, global = true, env = "VAULTEMORT_PEERS", value_delimiter = ',', value_parser = parse_peer)]
    peers: Vec<PeerTarget>,
    /// UDP port for dynamic IP peer probing (0 disables listening).
    #[arg(long, global = true, env = "VAULTEMORT_PROBE_PORT", default_value_t = DEFAULT_PROBE_PORT)]
    probe_port: u16,
    /// Deadline for publish confirmation and sync checks (e.g. 500ms, 20s, 5m).
    #[arg(long, global = true, env = "VAULTEMORT_CHECK_TIMEOUT", default_value = "20s", value_parser = parse_duration)]
    check_timeout: Duration,
}

#[derive(Args)]
pub(super) struct PublishOptions {
    /// Save locally and attempt broadcast without a delivery guarantee (file storage only).
    #[arg(long)]
    pub(super) no_confirm: bool,
    #[arg(long, num_args = 2, value_names = ["PATH", "VALUE"], allow_hyphen_values = true)]
    set: Vec<String>,
    #[arg(long, value_name = "PATH")]
    delete: Vec<String>,
    #[arg(long, num_args = 2, value_names = ["PATH", "ID"])]
    add_member: Vec<String>,
    #[arg(long, num_args = 2, value_names = ["PATH", "ID"])]
    remove_member: Vec<String>,
}

pub(super) fn parse() -> (Cli, Vec<Operation>) {
    let mut matches = Cli::command().get_matches();

    let publish_operations = matches
        .subcommand_matches("publish")
        .map(publish_operations_in_argument_order)
        .unwrap_or_default();

    let cli = Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.exit());

    (cli, publish_operations)
}

pub(super) fn network_config(options: NetworkOptions) -> NetworkConfig {
    let (peers, probe_peers) = resolve_peers(options.peers, options.probe_port);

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

pub(super) fn publish_operations_in_argument_order(matches: &ArgMatches) -> Vec<Operation> {
    let mut operations_by_position = BTreeMap::new();

    let mut add_pairs = |flag: &str, make_operation: fn(String, String) -> Operation| {
        let Some(values) = matches.get_many::<String>(flag) else {
            return;
        };

        let positions = matches.indices_of(flag).expect("clap indexes each value");
        let mut arguments = positions.zip(values.cloned());

        while let Some((position, path)) = arguments.next() {
            let (_, value) = arguments.next().expect("clap requires two values");
            operations_by_position.insert(position, make_operation(path, value));
        }
    };

    add_pairs("set", Operation::Set);
    add_pairs("add_member", Operation::AddMember);
    add_pairs("remove_member", Operation::RemoveMember);

    if let Some(paths) = matches.get_many::<String>("delete") {
        let positions = matches
            .indices_of("delete")
            .expect("clap indexes each value");

        for (position, path) in positions.zip(paths) {
            operations_by_position.insert(position, Operation::Delete(path.clone()));
        }
    }

    operations_by_position.into_values().collect()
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

    Ok(Duration::from_millis(millis))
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
