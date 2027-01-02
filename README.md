<p align="center">
  <img src="./.readmeAssets/vaultemort-logo.png" alt="Vaultemort logo" width="400" />
</p>

# Vaultemort

Vaultemort is a CLI that distributes Ed25519-signed, `age`-encrypted application secrets over an Iroh peer-to-peer mesh. No central server to run. No vendor holding your keys.

Full documentation and CLI reference: [vaultemort-org.github.io/docs](https://vaultemort-org.github.io/docs/).

## Why build another secrets tool?

In this era of AI-assisted hacking, I wanted to host and control my application secrets myself rather than hand them to a third-party SaaS.

I looked at HashiCorp Vault, but it is centralised. I tried Infisical, but it is too complex to set up and still centralised. AWS Secrets Manager and Bitwarden Secrets Manager both get expensive quickly once you grow past a handful of services.

So I combined battle-tested technologies for distribution, signing, and encryption (Iroh, Ed25519, and age) and built a decentralised secrets tool with no central server to babysit.

## Install

Install the `vaultemort` binary from source with Cargo, or download a static Linux musl binary from the [GitHub Releases](https://github.com/vaultemort-org/vaultemort/releases) page.

```sh
# Install from source (Rust 1.85+ / edition 2024)
cargo install --git https://github.com/vaultemort-org/vaultemort

# Or fetch the prebuilt static Linux binary (v0.1.0)
curl -fsSL https://github.com/vaultemort-org/vaultemort/releases/download/v0.1.0/vaultemort-v0.1.0-x86_64-unknown-linux-musl.tar.gz | tar -xz
```

## Roles & concepts

- **Root**: the pinned Ed25519 trust anchor embedded in every node's token. Every node uses it to verify incoming vault revisions, and root is used to initialize the vault, enroll or revoke rotatable admins, and store admin-only metadata.
- **Admin**: a rotatable identity enrolled by Root. Admins publish secrets, manage path read grants, store admin-only metadata, and sign new vault revisions.
- **Member**: a node (app server, worker, CI job) that holds only its own token and can decrypt secrets under its granted paths. A member with no path grants can still run as a mesh node without decrypting any secrets.
- **Revision**: a monotonically versioned, Ed25519-signed snapshot (`vaultemort.json`) broadcast across peers.
- **Path**: directory-style paths such as `/app/` or `/staging/`. Paths can be nested (for example `/app/payments/`), and granting a parent path automatically grants access to all nested paths beneath it.

## Token & peers

Every node joins a vault with a single dot-separated `VAULTEMORT_TOKEN`, which should always be treated as a secret as a whole. The same Ed25519 keypair acts as the node's signing key, its Iroh peer ID, and (via X25519 conversion) its `age` encryption identity.

```text
<root_id>.[<peer_id>...].<vault_id>.<private_key>
```

- **`root_id`** *(public)*: Pinned Ed25519 public key of the vault root. Every node uses it to verify the signature chain of incoming revisions.
- **`peer_id…`** *(public · optional)*: One or more dot-separated bootstrap peer IDs embedded directly in the token. You can add additional peer IDs at any time for redundancy, or pass them with `--peers`.
- **`vault_id`** *(public)*: Shared Iroh topic identifier that connects nodes belonging to the same vault on the vaultemort mesh.
- **`private_key`** *(private)*: Each node has its own private key. Root and admins use their private keys to sign revisions and encrypt secrets for authorized readers, while members use theirs to decrypt granted paths. Because this key is embedded in the token, treat the entire token as a secret.

## Architecture

There is no central vault server. Every online node keeps a copy of the same signed `vaultemort.json` file and syncs newer revisions over vaultemort mesh, powered by [Iroh](https://iroh.computer/).

Each secret is encrypted with [age](https://age-encryption.org/) so only members granted its path can read it. A mesh node with no read grants can still store and share the vault file with other peers without being able to read any secrets.

## Examples

### Bootstrap a vault

Generate the root identity once, initialize the vault file, and enroll a rotatable admin identity for day-to-day operations.

> [!CAUTION]
> All Vaultemort tokens contain that node's private key and should be treated as secrets. Store `ROOT_TOKEN` offline after enrolling an admin.

```sh
# 1. Generate the root identity (outputs ID and VAULTEMORT_TOKEN)
vaultemort generate-admin

export VAULTEMORT_TOKEN="<ROOT_TOKEN>"
export VAULTEMORT_URI="./vault/vaultemort.json"

# 2. Initialize the vault
vaultemort publish --no-confirm

# 3. Create a rotatable admin identity (inherits root + mesh topic)
vaultemort generate-admin
# -> save the printed ID as <ADMIN_ID> and VAULTEMORT_TOKEN as <ADMIN_TOKEN>

# 4. Enroll the admin
vaultemort add-admin <ADMIN_ID>
```

### Manage secrets

Admins set, update, and delete secrets with `<ADMIN_TOKEN>`. Multiple flags on `vaultemort publish` apply in order inside one atomic, signed commit.

```sh
export VAULTEMORT_TOKEN="<ADMIN_TOKEN>"
export VAULTEMORT_URI="./vault/vaultemort.json"

# Set multiple secrets in one atomic commit
vaultemort publish \
  --set /app/DB_URL "postgres://..." \
  --set /app/API_KEY "secret-1"

# List readable paths (values are never printed)
vaultemort secrets

# Update or delete a secret
vaultemort publish --set /app/API_KEY "secret-2"
vaultemort delete /app/API_KEY
```

### Grant access

Generate a member identity and grant it read access to one or more directory paths. Revoking a member immediately re-encrypts every affected secret for the remaining readers.

```sh
# Generate a member and grant /app/ in one step
vaultemort generate-member-id --add-to /app/

# Inspect and update grants later
vaultemort members
vaultemort add-member /app/ <MEMBER_ID>
vaultemort remove-member /app/ <MEMBER_ID>
```

### Run an app

On application servers, use `vaultemort run` to sync over the vaultemort mesh and supervise your process. Secrets under the granted path are injected as environment variables; the child process restarts only when its effective decrypted secrets change. If a separate `vaultemort agent` already maintains the local replica file, pass `--sync local` to watch only the local file without opening another mesh peer.

```sh
export VAULTEMORT_TOKEN="<MEMBER_TOKEN>"
export VAULTEMORT_URI="./vault/vaultemort.json"

# Live sync over vaultemort + supervise process
vaultemort run /app/ -- ./my-app

# Poll on a fixed interval instead of staying connected
vaultemort run --sync interval --interval 5m /app/ -- ./my-app

# Watch only the local replica file (when a separate agent handles mesh sync)
vaultemort run --sync local /app/ -- ./my-app

# Run as a mesh-only peer without supervising an app
vaultemort agent
```

### CI / GitHub Actions

For ephemeral runners, use `memory://` with `--peers` to sync from an online peer and write the decrypted secret directly to stdout without touching disk.

```sh
# Read without writing a replica to disk
vaultemort --uri memory:// get --peers <SEED_ID> /app/DB_URL

# Or sync once into a local replica and read multiple keys
vaultemort sync --peers <SEED_ID>
vaultemort get /app/DB_URL
vaultemort get /app/API_KEY
```

### Replicas & URIs

`VAULTEMORT_URI` (or `--uri`) selects where the local replica lives: a plain file path, a `file:///` URI, or `memory://`. The default is `file:///var/lib/vaultemort/vaultemort.json`.

### Publish confirmation

By default, `vaultemort publish` waits up to 20 seconds (`--check-timeout`) for at least one peer to confirm the exact signed revision. If no peer confirms in time, the command exits nonzero while keeping the local commit.

Use `--no-confirm` when initializing a vault or handing a change to an agent watching the same local file.

## Web & desktop UI

[Hogvaults](https://github.com/vaultemort-org/hogvaults) is the web UI for Vaultemort. It runs Vaultemort under the hood compiled to WebAssembly, so signing, encryption, and decryption happen locally and your token never leaves the browser.

An experimental Tauri desktop build is also available for Linux and macOS, adding OS keyring storage so you can save and switch between multiple vault connections. Prebuilt binaries are available on [Hogvaults Releases](https://github.com/vaultemort-org/hogvaults/releases).
