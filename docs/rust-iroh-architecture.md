# Vaultemort v2: Rust and iroh architecture

Status: proposed architecture, recorded from design discussion. This document
specifies intended behavior; it is not an implementation.

## Goals

- Replace the Bash implementation with a custom Rust application.
- Replace Serf and existing transfer orchestration with iroh-docs.
- Preserve the current CLI's concepts and behavior where practical.
- Represent the complete vault as JSON.
- Keep age encryption for secret values.
- Replace SSH signing with Ethereum-compatible signing.
- Support atomic activation of a complete vault on each machine.
- Support publishing multiple changes in one operation.
- Support continuous and periodic agent synchronization.
- Minimize memory use, with measurements guiding the synchronization default.

Atomicity is per machine, not a globally coordinated rollout.

## Library-first architecture

Vaultemort is first and foremost a reusable Rust library. The CLI is a consumer
of that library, not the owner of the core implementation.

- The library owns vault models, validation, signing and verification,
  encryption and decryption, access rules, ordered batch changes, version
  acceptance, persistence, and iroh synchronization.
- Expose these capabilities through a public Rust API that can be embedded
  without invoking the CLI or parsing its output.
- The CLI handles argument parsing, user-facing input/output, configuration
  loading, and process exit codes, delegating core behavior to the library.
- Agent orchestration should be reusable through the library rather than tied
  to command-line argument types or terminal interaction.
- Test core behavior at the library boundary; test CLI parsing and presentation
  separately.

## CLI configuration

### Vault location

`--uri <URI>` overrides `VAULTEMORT_URI` (default: `file:///var/lib/vaultemort/vaultemort.json`).
A local file URI or plain path names a regular file containing the signed vault.
The only companion is an empty `<filename>.lock` file. Remote hosts are unsupported.
Iroh documents, blobs and discovered peers live in memory for the network session.

`memory://` selects a process-local replica, including Iroh documents, blobs,
peer addresses and coordination state. CLI commands synchronize before
using that replica and require peer confirmation for changes. Only filesystem
replicas can initialize a vault or publish with `--no-confirm`.

Rust callers can clone a `Storage::memory()` handle to reuse a verified vault
across operations. A new handle starts empty. An explicit refresh contacts a
peer even if the handle already has data.

### Iroh networking

Expose supported iroh networking settings through namespaced CLI options:

```text
--iroh-<flagname>
```

Make relevant endpoint, bind address/port, relay, discovery, and connection
settings configurable where supported by the selected iroh version. Define the
concrete flags against verified library APIs rather than assuming iroh provides
an arbitrary CLI flag passthrough.

- Parse these flags into a typed library networking configuration.
- Keep CLI option names out of the core networking implementation.
- Apply the configured settings consistently to publishing, joining, live
  listening, and periodic synchronization wherever networking is used.
- Reject unknown or unsupported flags with a clear error.

### Automatic LAN discovery

Enable iroh-compatible mDNS discovery by default. No extra discovery arguments
are required on a local network:

```bash
vaultemort agent
```

While networking is active, announce the machine's unique endpoint, listen for
compatible local endpoints, and feed discovered peers into synchronization of
the configured shared vault document. Unrelated endpoints may be discovered;
discovery itself does not establish document membership or vault authorization.

mDNS supplies endpoint addresses, not the shared document capability or author.
Those must already be configured. It requires working local multicast and does
not discover peers across arbitrary network boundaries.

Proposed application flags:

- `--iroh-mdns=false`: disable automatic LAN discovery.
- `--iroh-peer <peer-address>`: optionally specify a bootstrap peer; repeatable
  for redundancy or cross-network connections.

These are Vaultemort options backed by library networking configuration, not
built-in iroh CLI flags. Explicit peer addresses are optional on a LAN where
mDNS works. Persist learned peers for subsequent synchronization attempts.

Use one compatible mDNS implementation across Vaultemort instances. Iroh's
default endpoint preset does not enable mDNS automatically; the library must
explicitly integrate it.

In interval mode, discovery is active during each networking check rather than
requiring an always-running discovery service. Previously learned or explicitly
configured peers can also be used.

A future web application's native backend can use mDNS through the library.
Direct browser clients cannot use this native mDNS mechanism and require a
different connection path.

## CLI action reference

This is the proposed command surface, not a list of implemented commands.
Examples assume `VAULTEMORT_TOKEN` and any required local signing identity are
configured. Signing-key input and shared iroh configuration syntax still need
definition; there are no role-specific read/write tickets.

### Identities

| Action | Example | Description |
| --- | --- | --- |
| `generate-member-id` | `vaultemort generate-member-id` | Generate an age identity and a token containing the configured root addresses. |
| `generate-member-id --add-to` | `vaultemort generate-member-id --add-to /app/` | Generate a member and grant path access; requires root/admin authorization. |
| `generate-admin` | `vaultemort generate-admin` | Proposed: generate an Ethereum private key/address and age identity; registration requires root authorization. |

### Admins

| Action | Example | Description |
| --- | --- | --- |
| `admins` | `vaultemort admins` | List authorized admin addresses and their age public keys. |
| `add-admin` | `vaultemort add-admin 0xAddress age1...` | Root-only: authorize signing, grant read-all access, and re-encrypt affected secrets. |
| `remove-admin` | `vaultemort remove-admin 0xAddress` | Root-only: revoke signing and automatic read-all access, and re-encrypt affected secrets. |

### Access

| Action | Example | Description |
| --- | --- | --- |
| `members` | `vaultemort members` | List directory path access grants and age public keys. |
| `add-member` | `vaultemort add-member /app/ age1...` | Grant directory path read access and publish the updated vault. |
| `remove-member` | `vaultemort remove-member /app/ age1...` | Remove a grant and publish; other matching grants still apply. |

### Publishing

```bash
vaultemort publish \
  --set /app/TOKEN "$TOKEN" \
  --set /app/PASSWORD "$(cat password.txt)" \
  --add-member /app/ age1new... \
  --remove-member /app/ age1old... \
  --delete /app/OLD_SECRET
```

| Option | Description |
| --- | --- |
| `--set <secret-path> <value>` | Add or replace a secret. |
| `--delete <secret-path>` | Delete a secret. |
| `--add-member <path> <age-public-key>` | Add an access grant. |
| `--remove-member <path> <age-public-key>` | Remove an access grant. |

Apply operations first to last, then encrypt, sign, and publish one complete
vault. A failure before commit leaves the accepted vault unchanged.

If no local vault exists, `publish` creates the configured vault file and
publishes it. No operations or secrets are required:

```bash
vaultemort publish --no-confirm
```

Initial creation requires a pinned root signer to establish the root-signed
admin-list state and the creator's read access. No separate `init` or
create-vault command is required. When a vault already exists, `publish` without
operations republishes its content with a new signed version.

Retain standalone deletion for compatibility:

```bash
vaultemort delete /app/OLD_SECRET
```

This is equivalent to `publish --no-confirm --delete /app/OLD_SECRET`.

### Reading and running

| Action | Example | Description |
| --- | --- | --- |
| `secrets` | `vaultemort secrets` | List readable secret paths from the accepted local vault without decrypting values. |
| `get` | `vaultemort get /app/TOKEN` | Decrypt a secret from the accepted local vault and write it to stdout. |
| `get --sync` | `vaultemort get --sync --peers <SEED_ID> /app/TOKEN` | Synchronize the local replica once with a peer, then read the secret. |
| `run` | `vaultemort run /app/ -- node server.js` | Sync over the mesh by default (`--sync live`, `--sync interval`, or `--sync local` for local-file-only watching), export readable secrets, and restart when effective values change. |

Pipe a secret into another command's stdin:

```bash
vaultemort get /app/TOKEN | command
```

### Agent

Continuously synchronize without managing an application:

```bash
vaultemort agent --sync live
```

Connect, synchronize, and disconnect periodically:

```bash
vaultemort agent --sync interval --interval 5m
```

Synchronize and manage an application using readable secrets beneath a path:

```bash
vaultemort run --sync live /app/ -- node server.js

vaultemort run --sync interval --interval 5m /app/ -- node server.js

vaultemort run --sync local /app/ -- node server.js
```

The agent validates and atomically activates acceptable newer vaults. It restarts
the application only when its effective decrypted environment changes.

### General options and help

| Option/action | Example | Description |
| --- | --- | --- |
| `--uri <URI>` | `vaultemort --uri memory:// get /app/TOKEN` | Select a local file or an in-memory replica. |
| `--iroh-<flagname>` | Concrete networking flags to be defined. | Configure supported iroh endpoint, relay, discovery, and connection settings. |
| `--iroh-mdns=false` | `vaultemort agent --iroh-mdns=false` | Disable default automatic LAN discovery; proposed Vaultemort flag. |
| `--iroh-peer <peer-address>` | `vaultemort agent --iroh-peer <peer-address>` | Optionally supply a bootstrap peer; repeatable; proposed Vaultemort flag. |
| `help` / `--help` | `vaultemort help` | Show usage and available commands. |
| `--version` | `vaultemort --version` | Show the binary version, not the accepted vault version. |

## Identities and roles

### Signing identity

A signing identity consists of:

- An Ethereum-compatible private key, which stays local and signs updates.
- Its Ethereum address, which serves as the public identity.

Do not require users to manage a separate raw signing public key or SSH key.
Verification recovers the signing address and checks its authorization.

Implement local CLI signing first. A future WebUI can request a MetaMask
signature for the same payload.

### Roots

- One or more root addresses are pinned in the initial identity token.
- Any one pinned root may authorize a change; this is not threshold multisig.
- Roots may add and remove admins.
- Roots may add, update, and delete secrets and grant or revoke access.
- Roots have read-all access through their age identities.
- Downloaded vault content cannot replace the token's trusted roots.

### Admins

An admin is a normal worker with:

- An age identity.
- Read access to `/`.
- An Ethereum signing address authorized by a root.

Admins may manage secrets and access and sign vault updates. They may not
change the admin list.

### Workers

- Workers use their age private keys to decrypt permitted secrets.
- Workers do not have authority to sign vault updates.
- Signing and decryption identities are separate.

## Identity token and joining

The token format is:

```text
<root-address>.<root2-address>.<private-age-key>
```

There is at least one root address. `generate-member-id` generates an age
identity and assembles the token using the configured root addresses.

The token contains no Ethereum private key and no iroh ticket.

All members use the same iroh document identity and shared write capability.
Everyone may read and write at the transport layer; there are no separate
worker read tickets or publisher write tickets. Transport access does not
establish vault validity.

All members also use the same document author identity for the fixed `vault`
entry. This is separate from each machine's endpoint identity and from the
Ethereum identities used to authorize vault content.

The mechanism for provisioning the shared document capability and author,
bootstrap peer information, and local signing-key input remains to be defined.
The identity token format does not change. Ethereum and age private keys must
not be included in the replicated JSON or logs.

## Vault JSON

Illustrative shape:

```json
{
  "schema_version": 1,
  "vault_id": "<unique-vault-id>",
  "admins_version": "1760000000",
  "version": "1760000010",
  "admins": {
    "0xAdminAddress": "age1admin..."
  },
  "access": {
    "/": ["age1root...", "age1admin..."],
    "/app/": ["age1worker..."]
  },
  "secrets": {
    "/app/TOKEN": "<encoded-age-ciphertext>",
    "/app/backend/DATABASE_URL": "<encoded-age-ciphertext>"
  },
  "admins_signature": {
    "signer": "0xRootAddress",
    "signature": "0x..."
  },
  "vault_signature": {
    "signer": "0xAdminAddress",
    "signature": "0x..."
  }
}
```

- `access` replaces the old `keys` records.
- Secret values are individually encrypted with age.
- The JSON container is not itself an encrypted outer vault.
- Paths, public identities, access grants, and other metadata are visible to
  peers that receive the JSON.
- Versions are decimal strings to avoid precision loss in JSON consumers.
- The final wire schema and ciphertext encoding require implementation tests.

## Paths and access

- Paths are hierarchical, separated by `/`.
- Access is granted per directory path, respecting whole segment boundaries.
- `/` grants read access to every secret.
- `/app/` includes `/app/backend/TOKEN`, but not `/application/TOKEN`.
- Grants are additive; there are no deny rules.
- Recipients for a secret are the union of all matching access grants.
- Roots and admins have read-all access.

The current interpretation of the requested path syntax is:

- Segments contain letters, digits, `-`, and `.`.
- Paths contain no spaces.
- Exact `.` and `..` segments should be rejected to avoid ambiguity.

The exact validator should be confirmed before implementation, including
compatibility with existing environment-variable names.

## Signatures

Use EIP-712 typed-data signing with Ethereum-compatible keys.

- CLI signing is the initial implementation.
- Future MetaMask integration uses `eth_signTypedData_v4`.
- No blockchain transaction, contract deployment, gas, or network connection
  is needed for local signing and verification.
- The private key and address are the user-facing signing identity.

### Vault signature

Proposed typed payload:

```text
PublishVault {
  vaultId: bytes32
  adminsVersion: uint64
  version: uint64
  content: string
}
```

`content` is the canonical JSON representation of the unsigned vault content.
It covers all security-relevant fields, including the admin list, access,
and encrypted secret values. Signature fields are excluded to avoid circular
signing.

The verifier must ensure typed metadata matches the corresponding JSON fields
and must independently validate the root's admin-list signature.

Proposed EIP-712 domain:

```text
name: "Vaultemort"
version: "1"
salt: <vault identity as bytes32>
```

Use the vault identity for domain separation. Do not invent a verifying contract
or chain dependency for an off-chain application.

### Admin-list signature

A separate `AuthorizeAdmins` typed payload is signed by a pinned root and binds:

- Vault identity.
- Admin-list version.
- The complete mapping of admin signing addresses to age public keys.

An ordinary vault update may preserve the existing valid admin-list signature.
An admin-list change requires a new root signature.

### Encoding requirements

The precise canonical JSON scheme and EIP-712 types must be fixed and tested
across Rust and JavaScript before implementation is considered compatible.
They must reject ambiguous inputs, including duplicate JSON keys.

MetaMask receives encrypted secret values, not decrypted plaintext. A future
WebUI should show a meaningful change summary before requesting the signature;
large ciphertext strings are not practical to review in a wallet dialog.

## Encryption and revocation

### Adding an admin

- Requires a root.
- Registers the signing address and age public key.
- Grants read-all access.
- Re-encrypts all existing secrets to include the new recipient where needed.

### Removing an admin

- Requires a root.
- Removes signing authorization and the automatic read-all grant.
- Re-encrypts secrets whose effective recipient sets change.
- Any independently retained access grants must be handled explicitly.

### Other access changes

- Roots and admins may add or remove age public keys at directory paths.
- Compute recipients using the final access state of the publication.
- Re-encrypt each secret whose effective recipient set changes.
- The publisher must be able to decrypt affected secrets.
- If required decryption or encryption fails, abort the whole publication.

Removing signing authority alone does not require re-encryption; removing
read access does.

Revocation cannot erase previously obtained plaintext or make old ciphertext
undecryptable with an already-held key. Rotate the actual application
credentials when previously disclosed values must stop working.

Removing an admin revokes application authorization, not transport access:
everyone retains the shared iroh read/write capability. Application validation
rejects unauthorized publications, but this does not provide transport-level
exclusion or denial-of-service protection.

## Batch publication

Use one `publish` command with repeatable operations. No persistent draft or
prepare/commit workflow is required.

```bash
vaultemort publish \
  --set /app/TOKEN "$TOKEN" \
  --set /app/PASSWORD "$(cat password.txt)" \
  --add-member /app/ age1new... \
  --remove-member /app/ age1old... \
  --delete /app/OLD_SECRET
```

Operations:

```text
--set <secret-path> <value>
--delete <secret-path>
--add-member <path> <age-public-key>
--remove-member <path> <age-public-key>
```

Values are ordinary command-line arguments. Shell variables and command
substitution work normally. There is no special file argument syntax.

Command-line values may be exposed in process arguments or shell history. This
trade-off is accepted.

### Ordering: first to last

Apply operations in argument order, from first to last. A later operation
overrides an earlier operation on the same secret or membership.

```bash
vaultemort publish \
  --set /app/TOKEN first \
  --delete /app/TOKEN \
  --set /app/TOKEN final
```

The final value is `final`. Adding and then removing the same membership leaves
it removed; removing and then adding it leaves it present.

### Publication transaction

1. Parse the credentials and validate every operation before accessing the replica.
   Malformed input exits with status 2, even if the directory is inaccessible.
2. Open the accepted vault and check the signer's authority on that revision.
   If no vault exists, only a pinned root can open an initial draft, even for an
   empty batch. The draft enrolls the creating root with read access.
3. Apply them in order to an in-memory working state.
4. Validate the final state and the publisher's authority.
5. Compute final access grants and encrypt/re-encrypt affected secrets.
6. Assign one version.
7. Sign the complete update.
8. Under the local commit lock, check the revision that was opened in step 2.
   Reject a stale draft; otherwise durably activate the sealed vault.
9. Release the commit lock and broadcast the signed bytes to the shared document.
   By default, keep the endpoint open until one peer confirms the exact revision
   or `--check-timeout` expires. A timeout leaves the local commit intact.
   With `--no-confirm`, save locally and make a best-effort broadcast. A running
   agent watches the file for changes. Intermediate revisions may never reach a peer.

The creating root is enrolled in the root-signed admin list with its age
public key, so its read-all access cannot be removed by an admin.

If any operation or required cryptographic step fails, publish nothing.
Workers never activate intermediate batch states.

Root-only admin changes and their required re-encryption must likewise produce
a coherent complete vault. Existing role-management commands should remain
available where practical; their final CLI syntax is not specified here.

## Versions and concurrency

For file and memory replicas, `storage::read` returns a snapshot of the bytes
and their hash (or no revision for an empty replica). The vault repository
verifies and prepares changes outside the lock. `storage::write` checks that
the revision still matches and replaces the bytes in one locked operation.
A concurrent change rejects the write. Publishers get `StaleDraft`; agents
recheck the peer publication against the new local revision on the next pass.

- `version` is Unix time in seconds.
- `admins_version` changes when a root changes the admin list.
- Compare accepted state lexicographically by:

```text
(admins_version, version)
```

The root-authorized admin-list version takes priority, followed by the ordinary
vault version. An old admin list must not override a newer accepted root
authorization merely because its vault timestamp is larger.

- Greater accepted ordering wins.
- Whole-vault concurrent writes are not merged.
- Same-second conflicting publications are outside the supported case.
- Publishers need reasonably synchronized clocks.
- Future-dated versions can delay acceptance of later publications; timestamp
  signing does not itself solve clock abuse.

## Simplest iroh publication model

- One iroh document per vault.
- One fixed key: `vault`.
- All members use the same shared document write capability and author identity.
- Each publication stores the complete signed JSON as one value.
- Read the current entry for that shared author and the fixed `vault` key.

Iroh entries are identified by namespace, author, and key. Sharing the namespace
and author gives all members the same logical entry. There is no shared
Ethereum signing identity: root/admin authorization is verified from the JSON
signatures, and secret confidentiality is enforced by age.

Iroh's latest selection uses its entry metadata timestamp, not the signed JSON's
version or authorization. The application does not scan history to find the
highest valid JSON version.

This intentionally simple design accepts the following behavior:

- If iroh's selected publication is invalid or older, reject it.
- Existing members keep their last accepted vault.
- Fresh members wait for an acceptable publication.
- Recovery relies on a later valid, newer publication becoming available.
- Historical fallback is not required.

Consequently, native latest selection is not by itself a guarantee that the
highest signed JSON version is selected from all stored candidates.

### Receive and activate

```text
iroh update
  -> download complete content
  -> parse and validate JSON
  -> verify signatures and authorization
  -> compare signed versions
  -> persist and atomically activate if newer
  -> notify local consumers
```

Entry metadata may arrive before its content blob is downloaded. Never activate
or restart an application on metadata arrival alone.
If the selected blob is missing, a publisher can restore it from its accepted
vault or the signed base of its pending edits when the content hash matches.
Otherwise, keep the edits pending until the blob arrives or the selection
changes. The document write time does not establish signed vault ordering.

Eventual convergence depends on reconnecting peers, content availability, and a
later acceptable publication reaching members. Joining cannot prove global
freshness when newer peers are unreachable.

## Agent modes

Illustrative CLI:

```bash
vaultemort run --sync live /app/ -- node server.js

vaultemort run --sync interval --interval 5m /app/ -- node server.js

vaultemort run --sync local /app/ -- node server.js
```

Final flag placement may change to preserve CLI compatibility.

### Live

- Keep networking and synchronization running.
- Subscribe to publication changes.
- Download, validate, and activate acceptable updates.

### Interval

- Connect and synchronize.
- Retrieve and download the selected publication.
- Validate and activate it if acceptable.
- Disconnect until the next configured check.

Periodic operation may reduce idle memory only if networking resources are
actually released. A small supervisor with a short-lived sync subprocess is a
candidate architecture because process exit releases that process's memory.
It is not yet an implementation requirement.

Benchmark idle memory, peak memory, CPU, and reconnect cost before choosing the
default. Do not assume periodic mode is automatically more memory-efficient.

### Application lifecycle

- Perform initial synchronization before launching the command.
- A fresh member waits for a valid vault.
- Decrypt readable secrets beneath the selected path.
- Export them as environment variables, preserving the current `run` behavior.
- Start the supplied command.
- Restart only when the effective decrypted environment changes.
- Activate all secrets from one publication together.
- On synchronization failure, retain the accepted vault and running application,
  report the failure, and retry.

Cached-start behavior, if desired, should be an explicit option rather than
silently weakening the initial-sync policy.

## Reading secrets

Preserve `get`:

```bash
vaultemort get /app/TOKEN
vaultemort get /app/TOKEN | command
```

- Read from the currently accepted local vault.
- Capture one consistent local snapshot for each read.
- Decrypt and write the value to stdout.
- Ordinary piping supplies another command's stdin.
- Fail if the secret is absent or cannot be decrypted.
- Do not implicitly promise global freshness or block for mesh synchronization.

## Local persistence and safety

A single JSON file stores the complete encrypted, signed vault and its versions.
Compute the revision hash from the file bytes. Write a private temporary file in
the same directory, sync it, then atomically rename it over the vault and sync
the directory. The companion lock file coordinates agents and writers and holds
no state. A command that cannot take the lock within 5 seconds fails instead of
waiting for a stuck process. A copy of the JSON is sufficient to start a new replica.

On Linux and Android, independent byte ranges coordinate file transactions,
agent ownership and short broadcasts. Other Unix systems lock the directory
for transactions and the companion file for the agent; short broadcasts may
overlap on those systems.

- Activation must expose either the complete previous or complete new vault.
- Use appropriate atomic persistence and crash-durability mechanisms.
- Restrict local files, identity material, and IPC access to authorized users.
- Do not log secret plaintext or private keys.
- Avoid persisting decrypted secret values.

## Implementation details still to finalize

- Provisioning the shared iroh document capability/author and bootstrap peers,
  plus CLI input for a local signing private key.
- Concrete `--iroh-<flagname>` options supported by the chosen iroh version.
- Canonical JSON encoding and exact EIP-712 schemas, with Rust/JavaScript test
  vectors.
- Vault identity generation and binding to the iroh document.
- Precise root age-identity enrollment and automatic read-all grant handling.
- Final path validator and environment-variable compatibility.
- Agent process layout and measured synchronization default.
- Legacy CLI compatibility and error behavior.

## Additional implementation notes

- Start the managed app only after a successful peer sync and verification of the complete vault.
- By default, `publish` waits for a peer to confirm the exact signed revision. `publish --no-confirm` commits and broadcasts without waiting for peer confirmation.
- Check the vault ID and pinned root against the signed JSON before accepting changes.
- Retry missing blobs by hash across peers. Reconnect using discovery or configured peers after restart.
- Retry offline peers with backoff and release sockets between interval checks.
- Cancel active sync checks and stop the managed process group on shutdown.
- Protect root read access with root-signed state; root age-key enrollment and rotation still need a defined procedure.
- Test Rust/JavaScript signing compatibility, version ordering, and crash recovery.

## References

- [Iroh documents overview](https://docs.iroh.computer/protocols/documents)
- [Iroh local discovery through mDNS](https://docs.iroh.computer/connecting/local-address-lookup)
- [Iroh entry timestamp and ordering implementation](https://github.com/n0-computer/iroh-docs/blob/main/src/sync.rs)
- [Iroh query definitions](https://github.com/n0-computer/iroh-docs/blob/main/src/store.rs)
- [Iroh cross-author latest selection](https://github.com/n0-computer/iroh-docs/blob/main/src/store/util.rs)
- [EIP-712](https://eips.ethereum.org/EIPS/eip-712)
- [MetaMask data signing](https://docs.metamask.io/wallet/how-to/sign-data/)
