<p align="center">
  <img src="./.readmeAssets/vaultemort-logo.png" alt="Vaultemort logo" width="400" />
</p>

# Vaultemort

Vaultemort is a CLI for distributing Ed25519-signed, `age`-encrypted application secrets over an Iroh peer-to-peer mesh.

---

## Root

Root is the pinned trust anchor embedded in every node's token. Use it only to bootstrap the vault and manage rotatable admins, then keep `ROOT_TOKEN` offline.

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

# Manage admins later
vaultemort admins
vaultemort remove-admin <ADMIN_ID>
```

---

## Admins

`vaultemort publish` waits for one peer to confirm the exact signed revision. The default timeout is 20 seconds (`--check-timeout`). A timeout returns a nonzero exit code but keeps the local commit. Check the vault before retrying.

Use `vaultemort publish --no-confirm` to broadcast without waiting, including when initializing a vault or handing a change to an agent already running on the same vault file.

`VAULTEMORT_URI` (or `--uri`) selects the replica: a vault file path, a `file:///` URI, or `memory://` for an in-memory replica that syncs from a peer first. The default is `file:///var/lib/vaultemort/vaultemort.json`. `VAULTEMORT_DIR` is no longer read; point `VAULTEMORT_URI` at `<old dir>/vaultemort.json` instead.

Admins perform day-to-day secret and member management using `<ADMIN_TOKEN>`. Any change re-encrypts only affected secrets and broadcasts a newly signed vault revision to the mesh.

```sh
export VAULTEMORT_TOKEN="<ADMIN_TOKEN>"
export VAULTEMORT_URI="./vault/vaultemort.json"

# 1. Publish secrets (flags are applied in order in one atomic commit)
vaultemort publish \
  --set /app/DB_URL "postgres://..." \
  --set /app/API_KEY "secret-1"

# 2. Create a member and grant it read access to /app/
vaultemort generate-member-id --add-to /app/
# -> pass the printed VAULTEMORT_TOKEN (<MEMBER_TOKEN>) to the target node

# 3. List readable secret paths (values are not printed)
vaultemort secrets

# 4. Update or delete secrets (connected members receive changes automatically)
vaultemort publish --set /app/API_KEY "secret-2"
vaultemort delete /app/API_KEY

# 5. Manage member grants (revoking re-encrypts secrets for remaining readers)
vaultemort members
vaultemort add-member /app/ <MEMBER_ID>
vaultemort remove-member /app/ <MEMBER_ID>
```

*(Optionally run `vaultemort agent` on an admin or root machine to stay online as a persistent peer.)*

---

## Members

Members only hold their own `<MEMBER_TOKEN>` and can decrypt secrets under their granted prefixes.

```sh
export VAULTEMORT_TOKEN="<MEMBER_TOKEN>"
export VAULTEMORT_URI="./vault/vaultemort.json"

# 1. Sync live over Iroh and supervise an app (injects /app/* as env vars;
#    restarts only when effective readable secrets change)
vaultemort run /app/ -- ./my-app

# Or sync on a fixed interval instead of staying connected
vaultemort run --sync interval --interval 5m /app/ -- ./my-app

# Or sync the local replica without running an app
# (prints its node id and vault id, then each peer it synced with)
vaultemort agent

# 2. One-shot sync and read (ideal for CI / GitHub Actions)
vaultemort get --sync --peers <SEED_ID> /app/DB_URL

# Or read without saving a replica to disk
vaultemort --uri memory:// get --peers <SEED_ID> /app/DB_URL

# Or sync once and read from the local replica later
vaultemort sync --peers <SEED_ID>
vaultemort get /app/DB_URL

# 3. Supervise an app against a local replica kept in sync by a separate `vaultemort agent`
#    (no mesh sync; restarts on local file changes)
vaultemort run --sync local /app/ -- ./my-app
```
