bats_require_minimum_version 1.5.0
bats_load_library bats-support
bats_load_library bats-assert

setup() {
  mkdir "$BATS_TEST_TMPDIR/bin"
  ln -s "$BATS_TEST_DIRNAME/../vaultemort.sh" "$BATS_TEST_TMPDIR/bin/vaultemort"
  PATH="$BATS_TEST_TMPDIR/bin:$PATH"

  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/admin_ed25519"
  export VAULTEMORT_DIR="$BATS_TEST_TMPDIR/admin vault" VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/admin_ed25519"

  vaultemort generate-member-id > "$BATS_TEST_TMPDIR/admin.identity"
  VAULTEMORT_TOKEN="$(cut -d' ' -f2 "$BATS_TEST_TMPDIR/admin_ed25519.pub").$(sed -n 's/^private key: //p' "$BATS_TEST_TMPDIR/admin.identity")"
  export VAULTEMORT_TOKEN
  echo "token (VAULTEMORT_TOKEN): $VAULTEMORT_TOKEN" >> "$BATS_TEST_TMPDIR/admin.identity"

  register_member web /app/
  register_member jobs /app/jobs/

  mkdir "$BATS_TEST_TMPDIR/web vault"
  local base_port=$((7000 + BATS_TEST_NUMBER * 10))
  declare -gA pids=() ports=([admin]=$base_port [web]=$((base_port + 2)) [jobs]=$((base_port + 4)))
  declare -gA netns=() hosts=()
}

teardown() {
  if (( ${#pids[@]} )); then kill "${pids[@]}"; fi
  wait
  if (( ${#netns[@]} )); then ip link del hub; fi
}

register_member() {
  local name=$1 path=$2

  vaultemort generate-member-id --add-to "$path" > "$BATS_TEST_TMPDIR/$name.identity"
}

token_of() {
  sed -n 's/^token (VAULTEMORT_TOKEN): //p' "$BATS_TEST_TMPDIR/$1.identity"
}

public_key_of() {
  sed -n 's/^public key: //p' "$BATS_TEST_TMPDIR/$1.identity"
}

add_admin() {
  local name=$1

  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/${name}_ed25519"
  vaultemort generate-member-id > "$BATS_TEST_TMPDIR/$name.identity"
  vaultemort add-admin "$(admin_key_of "$name")" "$(public_key_of "$name")"
}

vaultemort_as_admin() {
  local name=$1
  shift

  VAULTEMORT_TOKEN=$(token_of "$name") VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/${name}_ed25519" vaultemort "$@"
}

admin_key_of() {
  cut -d' ' -f2 "$BATS_TEST_TMPDIR/$1_ed25519.pub"
}

vaultemort_as() {
  local member=$1
  shift

  VAULTEMORT_TOKEN=$(token_of "$member") vaultemort "$@"
}

publish_secret() {
  local path=$1 value=$2

  printf %s "$value" | vaultemort publish "$path"
}

eventually() {
  for _ in {1..100}; do
    if "$@"; then return; fi
    sleep .5
  done

  return 1
}

on_node() {
  local node=$1
  shift

  VAULTEMORT_DIR="$BATS_TEST_TMPDIR/$node vault" VAULTEMORT_TOKEN=$(token_of "$node") \
    SERF_RPC_ADDR="127.0.0.1:$((ports[$node] + 1))" "$@"
}

start_agent() {
  local node=$1 agent=$2 join=${3:-} command network=()
  local rpc_address="127.0.0.1:$((ports[$node] + 1))"
  local flags=(-node="$node" -bind="${hosts[$node]:-127.0.0.1}:${ports[$node]}" -rpc-addr="$rpc_address")

  if [[ -n $join ]]; then flags+=(-join="${hosts[$join]:-127.0.0.1}:${ports[$join]}"); fi
  if [[ -n ${netns[$node]:-} ]]; then network=(nsenter -t "${netns[$node]}" -n); fi

  if [[ $agent == serf ]]; then
    command=(serf agent -event-handler="member-join,user:vaultemort=vaultemort handle >> $BATS_TEST_TMPDIR/$node.log 2>&1")
  else
    command=(vaultemort agent)
  fi

  VAULTEMORT_DIR="$BATS_TEST_TMPDIR/$node vault" VAULTEMORT_TOKEN=$(token_of "$node") SERF_RPC_ADDR=$rpc_address \
    "${network[@]}" "${command[@]}" "${flags[@]}" >> "$BATS_TEST_TMPDIR/$node.log" 2>&1 3>&- &
  pids[$node]=$!

  SERF_RPC_ADDR=$rpc_address eventually "${network[@]}" serf members > /dev/null
}

start_ipv6_network() {
  # Give each node its own network namespace with an unroutable IPv4 address, linked only over IPv6 like Fly's private network.
  local node index=0

  for node in "$@"; do
    index=$((index + 1))
    unshare --net sleep infinity 3>&- &
    pids[$node-network]=$!
    netns[$node]=$!
    hosts[$node]="[fd00::$index]"
    eventually has_own_network "$node"

    nsenter -t "${netns[$node]}" -n sh -c "
      ip link set lo up
      ip link add private type dummy
      ip link set private up
      ip addr add 172.19.$index.1/24 dev private"
    ip link add "veth-$node" type veth peer name "veth-$node-hub"
    ip link set "veth-$node" netns "${netns[$node]}"
    nsenter -t "${netns[$node]}" -n sh -c "
      ip link set veth-$node up
      ip addr add fd00::$index/64 dev veth-$node nodad"
  done

  ip link add hub type bridge
  ip link set hub up
  for node in "$@"; do
    ip link set "veth-$node-hub" master hub up
  done
}

has_own_network() {
  [[ $(readlink "/proc/${netns[$1]}/ns/net") != "$(readlink /proc/self/ns/net)" ]]
}

stop_agent() {
  local node=$1

  kill "${pids[$node]}"
  wait "${pids[$node]}" || true
  unset "pids[$node]"
}

vaults_match() {
  cmp -s "$BATS_TEST_TMPDIR/$1 vault/vault" "$BATS_TEST_TMPDIR/$2 vault/vault"
}

receive_vault() (
  # Load the tool without its entry point to test download failures synchronously.
  hash -r
  # shellcheck disable=SC1090
  source <(sed '$d' "$(command -v vaultemort)")
  _receive_vault "$1"
)

serve_vault() {
  local vault=$1 share
  share=$(mktemp -d "$BATS_TEST_TMPDIR/share.XXXXXX")
  cp "$vault" "$share/vault"

  (cd "$share" && exec sendme send vault --relay disabled --ticket-type addresses --no-progress) \
    < /dev/null > "$share/sendme.log" 2>&1 3>&- &
  pids[$share]=$!

  eventually grep -q '^sendme receive ' "$share/sendme.log"

  ticket=$(sed -n 's/^sendme receive //p' "$share/sendme.log")
}

start_app_on_web() {
  export APP_STARTS="$BATS_TEST_TMPDIR/app-starts" APP_STOPS="$BATS_TEST_TMPDIR/app-stops"
  cat > "$BATS_TEST_TMPDIR/app" <<'APP'
#!/bin/sh
trap 'sleep 2; echo "$TOKEN" >> "$APP_STOPS"; exit 0' TERM
echo "$TOKEN:${VAULTEMORT_TOKEN-unset}" >> "$APP_STARTS"
while :; do sleep 180; done
APP
  chmod +x "$BATS_TEST_TMPDIR/app"

  # "; :" keeps sh as the app's parent, so a restart has to stop the whole process group
  VAULTEMORT_DIR="$BATS_TEST_TMPDIR/web vault" VAULTEMORT_TOKEN=$(token_of web) \
    vaultemort run /app/ "'$BATS_TEST_TMPDIR/app'; :" >> "$BATS_TEST_TMPDIR/app.log" 2>&1 3>&- &
  pids[app]=$!

  eventually test -s "$APP_STARTS"
}

###############################
# members
###############################
@test "generate-member-id prints an age identity and a token trusting the same admins" {
  run vaultemort generate-member-id

  assert_success
  assert_line --regexp '^private key: 1[0-9A-Z]+$'
  assert_line --regexp '^public key: age1[a-z0-9]+$'
  assert_line "token (VAULTEMORT_TOKEN): ${VAULTEMORT_TOKEN%.*}.${lines[0]#private key: }"
}

@test "generate-member-id --add-to registers the member and the root at /" {
  run vaultemort members

  assert_equal "${#lines[@]}" 3
  assert_line "/ $(public_key_of admin)"
  assert_line "/app/ $(public_key_of web)"
  assert_line "/app/jobs/ $(public_key_of jobs)"
}

@test "generate-member-id rejects unknown options" {
  run vaultemort generate-member-id --unknown

  assert_failure
  assert_output '[vaultemort] expected [--add-to <PATH>]'
}

@test "add-member accepts any depth including /" {
  vaultemort add-member /app/deeply/nested/path/ "$(public_key_of jobs)"
  vaultemort add-member / "$(public_key_of jobs)"

  run vaultemort members
  assert_line "/app/deeply/nested/path/ $(public_key_of jobs)"
  assert_line "/ $(public_key_of jobs)"
}

@test "add-member rejects a path without leading and trailing slashes" {
  run vaultemort add-member app/web/ "$(public_key_of web)"
  assert_failure
  assert_output '[vaultemort] invalid member path'

  run vaultemort add-member /app/web "$(public_key_of web)"
  assert_failure
  assert_output '[vaultemort] invalid member path'
}

@test "add-member rejects a malformed public key" {
  local truncated_key
  truncated_key=$(public_key_of web)
  truncated_key=${truncated_key%?}

  run vaultemort add-member /app/web/ "$truncated_key"

  assert_failure
}

@test "add-member re-encrypts existing secrets for the new member" {
  publish_secret /other/TOKEN existing
  run vaultemort_as jobs get /other/TOKEN
  assert_failure

  vaultemort add-member /other/ "$(public_key_of jobs)"

  run vaultemort_as jobs get /other/TOKEN
  assert_output existing
}

@test "remove-member re-encrypts existing secrets without the member" {
  publish_secret /app/jobs/TOKEN existing

  vaultemort remove-member /app/jobs/ "$(public_key_of jobs)"

  run vaultemort_as jobs get /app/jobs/TOKEN
  assert_failure
  run vaultemort_as web get /app/jobs/TOKEN
  assert_output existing
}

@test "re-encryption keeps secrets the signer cannot read and says so" {
  add_admin alice
  publish_secret /app/TOKEN existing

  run env VAULTEMORT_TOKEN="$(token_of jobs)" VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" \
    vaultemort add-member /other/ "$(public_key_of jobs)"

  assert_success
  assert_output --partial \
    '[vaultemort] kept /app/TOKEN unchanged; this signer cannot read it, publish it again to re-encrypt'
  run vaultemort_as web get /app/TOKEN
  assert_output existing
}

###############################
# admins
###############################
@test "add-admin registers the admin" {
  add_admin alice

  run vaultemort admins

  assert_output "$(admin_key_of alice) $(public_key_of alice)"

  run vaultemort members
  assert_line "/ $(public_key_of alice)"
}

@test "generate-admin-id creates and adds an admin that can publish and read every secret" {
  publish_secret /app/jobs/TOKEN existing

  run vaultemort generate-admin-id "$BATS_TEST_TMPDIR/alice_ed25519"

  assert_success
  assert_line "ssh public key: $(admin_key_of alice)"
  assert_line "ssh private key (VAULTEMORT_SIGNING_SSH_PK_PATH): $BATS_TEST_TMPDIR/alice_ed25519"
  printf '%s\n' "${lines[@]}" > "$BATS_TEST_TMPDIR/alice.identity"
  run vaultemort admins
  assert_output "$(admin_key_of alice) $(public_key_of alice)"

  run vaultemort_as_admin alice get /app/jobs/TOKEN
  assert_output existing
  printf delegated | vaultemort_as_admin alice publish /app/TOKEN
  run vaultemort_as web get /app/TOKEN
  assert_output delegated
}

@test "generate-admin-id needs a root" {
  add_admin alice

  VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" run vaultemort generate-admin-id "$BATS_TEST_TMPDIR/bob_ed25519"

  assert_failure
  assert_output --partial '[vaultemort] rejected vault: its admin list has no valid root signature'
  run vaultemort admins
  assert_output "$(admin_key_of alice) $(public_key_of alice)"
}

@test "generate-admin-id refuses to overwrite a key file or take unknown options" {
  touch "$BATS_TEST_TMPDIR/existing"

  run vaultemort generate-admin-id "$BATS_TEST_TMPDIR/existing"
  assert_failure
  assert_output "[vaultemort] refusing to overwrite $BATS_TEST_TMPDIR/existing"

  run vaultemort generate-admin-id "$BATS_TEST_TMPDIR/alice_ed25519" --add
  assert_failure
  assert_output '[vaultemort] expected <SSH_KEY_FILE>'
}

@test "add-admin rejects a malformed public key" {
  run vaultemort add-admin not-a-key "$(public_key_of web)"

  assert_failure
  assert_output '[vaultemort] invalid admin public key'
}

@test "add-admin rejects a missing or malformed age key" {
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/alice_ed25519"

  run vaultemort add-admin "$(admin_key_of alice)"
  assert_failure
  assert_output '[vaultemort] invalid admin age public key'

  run vaultemort add-admin "$(admin_key_of alice)" age1notakey
  assert_failure
  assert_output '[vaultemort] invalid admin age public key'
}

@test "add-admin re-encrypts existing secrets so the admin reads every secret" {
  publish_secret /app/jobs/TOKEN existing

  add_admin alice

  run vaultemort_as_admin alice get /app/jobs/TOKEN
  assert_output existing
}

@test "remove-admin re-encrypts existing secrets without the admin" {
  add_admin alice
  publish_secret /app/TOKEN existing

  vaultemort remove-admin "$(admin_key_of alice)"

  run vaultemort members
  refute_line "/ $(public_key_of alice)"

  run vaultemort_as_admin alice get /app/TOKEN
  assert_failure
}

@test "admins sharing an age key keep / membership until the last admin is removed" {
  add_admin alice
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/bob_ed25519"
  vaultemort add-admin "$(admin_key_of bob)" "$(public_key_of alice)"
  publish_secret /app/TOKEN existing

  vaultemort remove-admin "$(admin_key_of alice)"
  run vaultemort_as alice get /app/TOKEN
  assert_output existing

  vaultemort remove-admin "$(admin_key_of bob)"
  run vaultemort_as alice get /app/TOKEN
  assert_failure
}

@test "replacing an admin age key moves / membership and re-encrypts existing secrets" {
  add_admin alice
  publish_secret /app/TOKEN existing
  vaultemort generate-member-id > "$BATS_TEST_TMPDIR/replacement.identity"

  vaultemort add-admin "$(admin_key_of alice)" "$(public_key_of replacement)"

  run vaultemort members
  refute_line "/ $(public_key_of alice)"
  assert_line "/ $(public_key_of replacement)"
  run vaultemort_as alice get /app/TOKEN
  assert_failure
  run vaultemort_as replacement get /app/TOKEN
  assert_output existing
}

@test "an admin can publish secrets" {
  add_admin alice

  printf delegated | VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" vaultemort publish /app/TOKEN

  run vaultemort_as web get /app/TOKEN
  assert_output delegated
}

@test "an admin cannot add or remove admins" {
  add_admin alice
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/stranger_ed25519"

  VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" run vaultemort add-admin "$(admin_key_of stranger)" "$(public_key_of web)"
  assert_failure
  assert_output --partial '[vaultemort] rejected vault: its admin list has no valid root signature'

  VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" run vaultemort remove-admin "$(admin_key_of alice)"
  assert_failure
  assert_output --partial '[vaultemort] rejected vault: its admin list has no valid root signature'
}

@test "a new root key takes over a vault whose admin list the previous root signed" {
  local new_root_token
  add_admin alice
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/new_root_ed25519"
  new_root_token="$(admin_key_of new_root).${VAULTEMORT_TOKEN##*.}"

  printf rotated | VAULTEMORT_TOKEN=$new_root_token VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/new_root_ed25519" \
    vaultemort publish /app/TOKEN
  printf delegated | VAULTEMORT_TOKEN=$new_root_token VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" \
    vaultemort publish /app/TOKEN

  run vaultemort admins
  assert_output "$(admin_key_of alice) $(public_key_of alice)"
  run vaultemort_as web get /app/TOKEN
  assert_output delegated
}

@test "a removed admin cannot change the vault" {
  add_admin alice
  publish_secret /app/TOKEN shared

  vaultemort remove-admin "$(admin_key_of alice)"

  run vaultemort admins
  assert_output ''

  VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" run vaultemort delete /app/TOKEN
  assert_failure
  assert_output --partial '[vaultemort] rejected vault: no valid signature from a root or a listed admin'
  refute_output --partial 'unbound variable'
  run compgen -G "$VAULTEMORT_DIR/.write.*"
  assert_failure
}

###############################
# secrets
###############################
@test "publish logs the published vault version and path" {
  run publish_secret /app/TOKEN shared

  assert_success
  assert_output --regexp '^\[vaultemort\] published vault version [0-9]+ \(/secrets/app/TOKEN\)$'
}

@test "a member reads every secret under its path and nothing outside it" {
  publish_secret /app/TOKEN app
  publish_secret /app/jobs/deep/TOKEN jobs

  run vaultemort_as web get /app/TOKEN
  assert_output app
  run vaultemort_as web get /app/jobs/deep/TOKEN
  assert_output jobs

  run vaultemort_as jobs get /app/jobs/deep/TOKEN
  assert_output jobs
  run vaultemort_as jobs get /app/TOKEN
  assert_failure
}

@test "member paths match whole segments" {
  publish_secret /app/jobsx/TOKEN other

  run vaultemort_as jobs get /app/jobsx/TOKEN

  assert_failure
}

@test "the root and admins read every secret, including ones no member can read" {
  add_admin alice
  publish_secret /nobody/TOKEN hidden

  run vaultemort get /nobody/TOKEN
  assert_output hidden
  run vaultemort_as_admin alice get /nobody/TOKEN
  assert_output hidden
}

@test "a key without membership cannot read secrets" {
  publish_secret /app/TOKEN shared
  register_member stranger /elsewhere/

  run vaultemort_as stranger get /app/TOKEN

  assert_failure
}

@test "get returns the published bytes unchanged" {
  printf '  padded\n\n' | vaultemort publish /app/PADDED
  printf 'a\0b' | vaultemort publish /app/BINARY

  vaultemort_as web get /app/PADDED > "$BATS_TEST_TMPDIR/padded"
  vaultemort_as web get /app/BINARY > "$BATS_TEST_TMPDIR/binary"

  printf '  padded\n\n' | cmp - "$BATS_TEST_TMPDIR/padded"
  printf 'a\0b' | cmp - "$BATS_TEST_TMPDIR/binary"
}

@test "delete removes the secret" {
  publish_secret /app/TOKEN shared

  vaultemort delete /app/TOKEN

  run vaultemort_as web get /app/TOKEN
  assert_failure
  assert_output '[vaultemort] secret not found'
}

@test "publish rejects an invalid secret path" {
  run publish_secret /app/not-a-variable-name value

  assert_failure
  assert_output '[vaultemort] invalid secret path'
}

@test "an untrusted signing key cannot change the vault" {
  publish_secret /app/TOKEN shared
  cp "$VAULTEMORT_DIR/vault" "$BATS_TEST_TMPDIR/vault-before"
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/stranger_ed25519"

  VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/stranger_ed25519" run vaultemort delete /app/TOKEN

  assert_failure
  assert_output --partial '[vaultemort] rejected vault: no valid signature from a root or a listed admin'
  cmp "$BATS_TEST_TMPDIR/vault-before" "$VAULTEMORT_DIR/vault"
}

@test "--dir selects the local vault" {
  publish_secret /app/TOKEN shared

  run vaultemort_as web --dir "$BATS_TEST_TMPDIR/other" get /app/TOKEN

  assert_failure
}

###############################
# run
###############################
@test "run exports secrets whose path starts with the prefix's whole segments" {
  publish_secret /app/FOO A
  publish_secret /app/FOO/BAR B
  publish_secret /app/FOOBAR C

  run --separate-stderr vaultemort_as web run /app/FOO 'echo "$FOO:$BAR:${FOOBAR-unset}"'

  assert_success
  assert_output A:B:unset
}

@test "run skips secrets the member cannot read" {
  publish_secret /app/WEB_ONLY web
  publish_secret /app/jobs/JOBS jobs

  run --separate-stderr vaultemort_as jobs run /app/ 'echo "${WEB_ONLY-unset}:$JOBS"'

  assert_output unset:jobs
}

@test "run keeps the member identity out of the app environment" {
  publish_secret /app/SHARED shared

  run --separate-stderr vaultemort_as web run /app/ 'echo "${VAULTEMORT_TOKEN-unset}"'

  assert_output unset
}

@test "run secrets override inherited variables and keep the rest of the environment" {
  publish_secret /app/PATH /app-specific-path
  publish_secret /app/RANDOM 4096
  publish_secret /app/command 'named like a local'
  publish_secret /app/environment 'named like a local too'
  umask 0022

  ENV_NAME=production LC_ALL=C.UTF-8 run --separate-stderr vaultemort_as web run /app/ \
    'echo "$PATH:$RANDOM:$command:$environment:$ENV_NAME:$LC_ALL:$(umask)"'

  assert_output '/app-specific-path:4096:named like a local:named like a local too:production:C.UTF-8:0022'
}

###############################
# vault download over sendme
###############################
@test "publishing waits for the shared vault lock before changing the vault" {
  publish_secret /app/TOKEN old
  cp "$VAULTEMORT_DIR/vault" "$BATS_TEST_TMPDIR/before"
  local lock
  exec {lock}> "$VAULTEMORT_DIR/.vault.lock"
  flock "$lock"
  cat > "$BATS_TEST_TMPDIR/bin/flock" <<'SH'
#!/bin/bash
touch "$BATS_TEST_TMPDIR/waiting"
exec /usr/bin/flock "$@"
SH
  chmod +x "$BATS_TEST_TMPDIR/bin/flock"

  publish_secret /app/TOKEN new > "$BATS_TEST_TMPDIR/publish.log" 2>&1 &
  pids[publish]=$!
  eventually test -f "$BATS_TEST_TMPDIR/waiting"
  cmp "$BATS_TEST_TMPDIR/before" "$VAULTEMORT_DIR/vault"
  /usr/bin/flock -u "$lock"
  exec {lock}>&-
  wait "${pids[publish]}"
  unset 'pids[publish]'

  run vaultemort get /app/TOKEN
  assert_output new
}

@test "a receiver rechecks the installed version after acquiring the shared vault lock" {
  publish_secret /app/TOKEN old
  serve_vault "$VAULTEMORT_DIR/vault"
  cp "$VAULTEMORT_DIR/vault" "$BATS_TEST_TMPDIR/web vault/vault"
  publish_secret /app/TOKEN new
  cp "$VAULTEMORT_DIR/vault" "$BATS_TEST_TMPDIR/new-vault"
  local lock
  exec {lock}> "$BATS_TEST_TMPDIR/web vault/.vault.lock"
  flock "$lock"
  cat > "$BATS_TEST_TMPDIR/bin/flock" <<'SH'
#!/bin/bash
touch "$BATS_TEST_TMPDIR/waiting"
exec /usr/bin/flock "$@"
SH
  chmod +x "$BATS_TEST_TMPDIR/bin/flock"

  on_node web receive_vault "$ticket" > "$BATS_TEST_TMPDIR/receive.log" 2>&1 &
  pids[receive]=$!
  eventually test -f "$BATS_TEST_TMPDIR/waiting"
  cp "$BATS_TEST_TMPDIR/new-vault" "$BATS_TEST_TMPDIR/web vault/vault"
  /usr/bin/flock -u "$lock"
  exec {lock}>&-
  wait "${pids[receive]}"
  unset 'pids[receive]'

  run on_node web vaultemort get /app/TOKEN
  assert_output new
}

@test "a replica installs a newer vault signed by a trusted admin" {
  publish_secret /app/TOKEN new
  serve_vault "$VAULTEMORT_DIR/vault"

  on_node web receive_vault "$ticket"

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" new
}

@test "a replica keeps its vault when an older one arrives later" {
  publish_secret /app/TOKEN old
  cp "$VAULTEMORT_DIR/vault" "$BATS_TEST_TMPDIR/old-vault"
  publish_secret /app/TOKEN new
  serve_vault "$VAULTEMORT_DIR/vault"
  on_node web receive_vault "$ticket"

  serve_vault "$BATS_TEST_TMPDIR/old-vault"
  on_node web receive_vault "$ticket"

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" new
}

@test "a replica installs a vault signed by a listed admin" {
  add_admin alice
  printf delegated | VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" vaultemort publish /app/TOKEN
  serve_vault "$VAULTEMORT_DIR/vault"

  on_node web receive_vault "$ticket"

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" delegated
}

@test "a replica keeps the root's admin removal over a later vault from the removed admin" {
  add_admin alice
  publish_secret /app/TOKEN shared
  cp -r "$VAULTEMORT_DIR" "$BATS_TEST_TMPDIR/alice vault"
  vaultemort remove-admin "$(admin_key_of alice)"
  printf stale | VAULTEMORT_DIR="$BATS_TEST_TMPDIR/alice vault" VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" \
    vaultemort publish /app/TOKEN
  serve_vault "$VAULTEMORT_DIR/vault"
  on_node web receive_vault "$ticket"

  serve_vault "$BATS_TEST_TMPDIR/alice vault/vault"
  on_node web receive_vault "$ticket"

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" shared
}

@test "a replica keeps the later admin change made by another root replica" {
  add_admin alice
  publish_secret /app/TOKEN shared
  cp -r "$VAULTEMORT_DIR" "$BATS_TEST_TMPDIR/second root vault"
  add_admin bob
  VAULTEMORT_DIR="$BATS_TEST_TMPDIR/second root vault" vaultemort remove-admin "$(admin_key_of alice)"
  printf stale | VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/alice_ed25519" vaultemort publish /app/TOKEN
  serve_vault "$BATS_TEST_TMPDIR/second root vault/vault"
  on_node web receive_vault "$ticket"

  serve_vault "$VAULTEMORT_DIR/vault"
  on_node web receive_vault "$ticket"

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" shared
}

@test "a replica rejects a vault signed by an untrusted key" {
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/stranger_ed25519"
  cp -r "$VAULTEMORT_DIR" "$BATS_TEST_TMPDIR/forged"
  printf evil | VAULTEMORT_DIR="$BATS_TEST_TMPDIR/forged" VAULTEMORT_SIGNING_SSH_PK_PATH="$BATS_TEST_TMPDIR/stranger_ed25519" \
    VAULTEMORT_TOKEN="$(cut -d' ' -f2 "$BATS_TEST_TMPDIR/stranger_ed25519.pub").${VAULTEMORT_TOKEN##*.}" \
    vaultemort publish /app/TOKEN
  serve_vault "$BATS_TEST_TMPDIR/forged/vault"

  run on_node web receive_vault "$ticket"

  assert_failure
  assert_output --partial '[vaultemort] rejected vault: '
  assert [ ! -e "$BATS_TEST_TMPDIR/web vault/vault" ]
}

@test "a replica rejects a vault whose version was raised after signing" {
  publish_secret /app/TOKEN new
  sed '1s/^[0-9]* /8999999999999999999 /' "$VAULTEMORT_DIR/vault" > "$BATS_TEST_TMPDIR/forged-vault"
  serve_vault "$BATS_TEST_TMPDIR/forged-vault"

  run on_node web receive_vault "$ticket"

  assert_failure
  assert_output --partial '[vaultemort] rejected vault: '
  assert [ ! -e "$BATS_TEST_TMPDIR/web vault/vault" ]
}

@test "a replica rejects a vault whose records were changed after signing" {
  publish_secret /app/TOKEN new
  sed '2d' "$VAULTEMORT_DIR/vault" > "$BATS_TEST_TMPDIR/forged-vault"
  serve_vault "$BATS_TEST_TMPDIR/forged-vault"

  run on_node web receive_vault "$ticket"

  assert_failure
  assert_output --partial '[vaultemort] rejected vault: '
  assert [ ! -e "$BATS_TEST_TMPDIR/web vault/vault" ]
}

###############################
# cluster over Serf
###############################
@test "a worker on a shared Serf agent downloads a multi-megabyte vault from the admin agent" {
  head -c 2000000 /dev/zero | vaultemort publish /app/BIG

  start_agent admin vaultemort
  start_agent web serf admin
  eventually vaults_match admin web

  assert_equal "$(on_node web vaultemort get /app/BIG | wc -c)" 2000000
  run cat "$BATS_TEST_TMPDIR/web.log"
  assert_output --partial '[vaultemort] receiving vault'
  assert_output --partial '[vaultemort] installed vault version '
}

@test "a worker on another host downloads the vault over the IPv6 address its Serf agent binds to" {
  publish_secret /app/TOKEN shared
  start_ipv6_network admin web

  start_agent admin vaultemort
  start_agent web serf admin
  eventually vaults_match admin web

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" shared
}

@test "a publication reaches the running worker and restarts its app with the new value" {
  publish_secret /app/TOKEN first
  start_agent admin vaultemort
  start_agent web serf admin
  eventually vaults_match admin web
  start_app_on_web

  printf online | on_node admin vaultemort publish /app/TOKEN 2> "$BATS_TEST_TMPDIR/publish.log"
  eventually grep -qx online:unset "$APP_STARTS"

  run grep -c '^\[vaultemort\] serving vault to peers in the background for up to 1m$' "$BATS_TEST_TMPDIR/publish.log"
  assert_output 1

  assert_equal "$(cat "$APP_STARTS")" $'first:unset\nonline:unset'
  assert_equal "$(cat "$APP_STOPS")" first
  run cat "$BATS_TEST_TMPDIR/admin.log"
  assert_output --partial '[vaultemort] broadcast vault ticket'
  run cat "$BATS_TEST_TMPDIR/app.log"
  assert_output --partial '[vaultemort] starting app '
  assert_output --partial '[vaultemort] restarting app; readable secrets changed '
}

@test "an offline worker keeps its app running and catches up after rejoining" {
  publish_secret /app/TOKEN first
  start_agent admin vaultemort
  start_agent web serf admin
  eventually vaults_match admin web
  start_app_on_web

  stop_agent web
  printf second | on_node admin vaultemort publish /app/TOKEN

  assert_equal "$(on_node web vaultemort get /app/TOKEN)" first
  assert_equal "$(cat "$APP_STARTS")" first:unset

  start_agent web serf admin
  eventually grep -qx second:unset "$APP_STARTS"

  assert_equal "$(cat "$APP_STARTS")" $'first:unset\nsecond:unset'
}

@test "a late machine downloads the vault from a worker while the admin is offline" {
  publish_secret /app/jobs/TOKEN first
  start_agent admin vaultemort
  start_agent web serf admin
  eventually vaults_match admin web

  stop_agent admin
  run on_node admin serf members
  assert_failure

  start_agent jobs vaultemort web
  eventually vaults_match web jobs

  assert_equal "$(on_node jobs vaultemort get /app/jobs/TOKEN)" first
}
