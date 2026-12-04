#!/bin/bash
set -euo pipefail

DIR=${VAULTEMORT_DIR:-/var/lib/vaultemort}
SELF=$(realpath "$0")

SEGMENT='[A-Za-z0-9][A-Za-z0-9._-]*'
NAME='[A-Za-z_][A-Za-z0-9_]*'
SECRET_PATH_PATTERN="^(/$SEGMENT)+/$NAME\$"
SSH_KEY='AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}'
TOKEN_PATTERN="^(${SSH_KEY}[.])+1[0-9A-Z]+\$"
SERVE_TIMEOUT=1m

###############################
# command line
###############################
main() {
  # Select the vault directory and dispatch the requested command.
  # 1. read directory option
  # 2. select command
  # 3. dispatch command

  # 1. read directory option
  if [[ ${1:-} == "--dir" ]]; then
    DIR=${2:?missing directory}
    shift 2
  fi

  DIR=$(realpath -m "$DIR")

  # 2. select command
  command=${1:-help}
  if [[ $# -gt 0 ]]; then shift; fi

  # 3. dispatch command
  case $command in
    help) help ;;
    generate-member-id) generate_member_id "$@" ;;
    generate-admin-id) generate_admin_id "$@" ;;
    add-member) add_member "$@" ;;
    remove-member) remove_member "$@" ;;
    members) list_members ;;
    add-admin) add_admin "$@" ;;
    remove-admin) remove_admin "$@" ;;
    admins) list_admins ;;
    publish) publish "$@" ;;
    delete) delete_secret "$@" ;;
    get) get "$@" ;;
    run) run "$@" ;;
    agent) agent "$@" ;;
    handle) handle ;;
    *) help >&2; return 1 ;;
  esac
}

help() {
  # Print command usage and examples.

  cat <<'HELP'
Usage: vaultemort [--dir <DIR>] <COMMAND>

  generate-member-id [--add-to <PATH>]              generate an age identity; optionally register it (admin)
  generate-admin-id <SSH_KEY_FILE>                  generate an SSH signing key and an age identity, and add the admin (root)
  agent [<SERF_FLAGS>]                              start Serf and sync this replica
  handle                                            handle a Serf member-join or vaultemort event (run by Serf)
  members                                           list <PATH> <MEMBER_PUBLIC_KEY> pairs
  add-member <PATH> <MEMBER_PUBLIC_KEY>             let the member read every secret under PATH (admin)
  remove-member <PATH> <MEMBER_PUBLIC_KEY>          revoke the member's access under PATH (admin)
  admins                                            list <ADMIN_PUBLIC_KEY> <AGE_PUBLIC_KEY> pairs besides the roots
  add-admin <ADMIN_PUBLIC_KEY> <AGE_PUBLIC_KEY>     let an SSH ed25519 public key body sign vaults and its age key read all (root)
  remove-admin <ADMIN_PUBLIC_KEY>                   revoke the admin; wins over its later vaults (root)
  publish <SECRET_PATH>                             read stdin unchanged, or prompt without echo (admin)
  delete <SECRET_PATH>                              delete a secret (admin)
  get <SECRET_PATH>                                 write a decrypted value to stdout
  run <PREFIX> '<SHELL_COMMAND>'                    export readable secrets and restart when their values change
  help                                              show this help

Paths:
  /.../NAME     secret path; NAME is the environment variable name used by run
  /.../         member path; its members read every secret below it, / reads all
  Roots and admins are automatically members at /. Membership and admin changes re-encrypt existing secrets.
  Secrets the signer cannot decrypt stay unchanged with a warning; publish them again to update access.
  Prefixes match whole path segments.

Environment:
  VAULTEMORT_TOKEN                trusted root SSH ed25519 public key bodies, then this machine's age private key without AGE-SECRET-KEY-, joined by dots
  VAULTEMORT_SIGNING_SSH_PK_PATH  SSH signing key; defaults to ~/.ssh/id_ed25519 (can use a public key with ssh-agent)
  VAULTEMORT_DIR                  local encrypted replica; defaults to /var/lib/vaultemort; --dir takes precedence

Example (vaultemort on PATH):
  # Set up an admin and worker, then publish and use a secret.
  # 1. create admin identity
  # 2. start admin agent
  # 3. register worker
  # 4. join worker
  # 5. publish secret
  # 6. read or run on worker
  # 7. update or remove access
  # 8. add, use and remove another admin

  # 1. create admin identity
  # Admin: save the printed private key in the token below; this SSH key becomes a root.
  vaultemort generate-member-id
  export VAULTEMORT_TOKEN="$(cut -d' ' -f2 ~/.ssh/id_ed25519.pub).<PRIVATE_KEY>"
  export VAULTEMORT_SIGNING_SSH_PK_PATH=~/.ssh/id_ed25519

  # 2. start admin agent
  # Admin: use a separate terminal with the same token.
  vaultemort agent

  # 3. register worker
  # Admin: save the printed worker token and public key.
  vaultemort generate-member-id --add-to /app/
  vaultemort members

  # 4. join worker
  # Worker: set its token in both the agent and application terminals.
  export VAULTEMORT_TOKEN='<WORKER_TOKEN>'
  vaultemort agent -join=<ADMIN_IP>:7946

  # 5. publish secret
  # Admin: pipe a value, or type a hidden value and press Enter.
  printf %s 'example-token' | vaultemort publish /app/TOKEN
  vaultemort publish /app/TOKEN

  # 6. read or run on worker
  vaultemort get /app/TOKEN
  vaultemort run /app/ 'node server.js'

  # 7. update or remove access
  # Admin: replace the value, delete the secret, or remove the worker.
  printf %s 'replacement' | vaultemort publish /app/TOKEN
  vaultemort delete /app/TOKEN
  vaultemort remove-member /app/ <MEMBER_PUBLIC_KEY>

  # 8. add, use and remove another admin
  # Root: create the admin's SSH key and age identity, and add the admin; hand over the key file and token.
  vaultemort generate-admin-id ./admin_ed25519
  vaultemort admins
  vaultemort members

  # Or, with keys the admin created: let its SSH key publish and its age key read every secret.
  vaultemort add-admin <ADMIN_PUBLIC_KEY> <AGE_PUBLIC_KEY>

  # New admin: join like a worker with its token, then publish with its own SSH key.
  export VAULTEMORT_TOKEN='<ADMIN_TOKEN>'
  export VAULTEMORT_SIGNING_SSH_PK_PATH=./admin_ed25519
  printf %s 'from-admin' | vaultemort publish /app/TOKEN

  # Root: remove the admin; workers reject its later vaults.
  vaultemort remove-admin <ADMIN_PUBLIC_KEY>

With an existing Serf agent, set -event-handler="member-join,user:vaultemort=/absolute/path/to/vaultemort.sh handle".
Serf shares every vault signed by a root or a listed admin, and workers keep the newest one, where a root's latest admin change always wins.
Set SERF_RPC_ADDR when using a custom Serf RPC address.
HELP
}

_die() {
  # Report an error and exit with failure.

  echo "[vaultemort] $*" >&2
  exit 1
}

###############################
# members
###############################
generate_member_id() {
  # Generate an age identity and optionally register it under a path.
  # 1. validate options
  # 2. generate age keys
  # 3. print identity
  # 4. register optional membership

  local path=${2:-} private_key public_key is_valid_usage=false

  # 1. validate options
  if [[ $# == 0 || ( $# == 2 && $1 == "--add-to" ) ]]; then is_valid_usage=true; fi
  [[ $is_valid_usage == true ]] || _die 'expected [--add-to <PATH>]'

  # 2. generate age keys
  private_key=$(age-keygen 2>/dev/null | grep '^AGE-SECRET-KEY-')
  public_key=$(age-keygen -y <<< "$private_key")
  private_key=${private_key#AGE-SECRET-KEY-}

  # 3. print identity
  echo "private key: $private_key"
  echo "public key: $public_key"
  if _is_valid_token; then echo "token (VAULTEMORT_TOKEN): ${VAULTEMORT_TOKEN%.*}.$private_key"; fi

  # 4. register optional membership
  if [[ -n $path ]]; then add_member "$path" "$public_key"; fi
}

add_member() {
  # Let a member read every secret under a path.
  # 1. validate path and key
  # 2. save membership

  local path=${1%/} member_key=$2

  # 1. validate path and key
  _is_member_path "$1" || _die 'invalid member path'
  _is_age_public_key "$member_key" || _die 'invalid member public key'

  # 2. save membership
  _save_record "/keys$path/$member_key" <<< "$member_key"
}

remove_member() {
  # Revoke a member's access under a path.
  # 1. validate path and key
  # 2. remove membership

  local path=${1%/} member_key=$2

  # 1. validate path and key
  _is_member_path "$1" || _die 'invalid member path'
  _is_age_public_key "$member_key" || _die 'invalid member public key'

  # 2. remove membership
  _save_record "/keys$path/$member_key" </dev/null
}

list_members() {
  # Print every member path and its member keys.
  # 1. find member records
  # 2. print path and key

  local record key path

  # 1. find member records
  while read -r record key; do
    if ! _is_member_record "$record"; then continue; fi

    path=${record#/keys}

    # 2. print path and key
    echo "${path%/*}/ $key"
  done < "$DIR/vault"
}

_is_member_path() {
  # Succeed for / or whole segments ending with a slash, such as /app/web/.

  local path=${1%/}

  [[ $1 == */ && $path =~ ^(/$SEGMENT)*$ ]]
}

_is_age_public_key() {
  # Succeed when age can encrypt to the key.

  [[ $1 =~ ^age1[a-z0-9]+$ ]] && age -r "$1" </dev/null >/dev/null 2>&1
}

###############################
# admins
###############################
generate_admin_id() {
  # Generate an SSH signing key and an age identity for a new admin, and add the admin.
  # 1. validate options
  # 2. generate SSH key
  # 3. generate and print age identity
  # 4. print SSH key
  # 5. add admin

  local key_file=${1:-} identity age_key ssh_key is_single_key_file=false is_key_file_taken=false

  # 1. validate options
  if [[ $# == 1 && -n $key_file && $key_file != -* ]]; then is_single_key_file=true; fi
  [[ $is_single_key_file == true ]] || _die 'expected <SSH_KEY_FILE>'
  key_file=$(realpath -m "$key_file")
  if [[ -e $key_file || -e $key_file.pub ]]; then is_key_file_taken=true; fi
  if [[ $is_key_file_taken == true ]]; then _die "refusing to overwrite $key_file"; fi

  # 2. generate SSH key
  ssh-keygen -q -t ed25519 -N '' -C vaultemort-admin -f "$key_file"
  ssh_key=$(cut -d' ' -f2 "$key_file.pub")

  # 3. generate and print age identity
  identity=$(generate_member_id)
  age_key=$(sed -n 's/^public key: //p' <<< "$identity")
  echo "$identity"

  # 4. print SSH key
  echo "ssh public key: $ssh_key"
  echo "ssh private key (VAULTEMORT_SIGNING_SSH_PK_PATH): $key_file"

  # 5. add admin
  add_admin "$ssh_key" "$age_key"
}

add_admin() {
  # Let an SSH key sign vaults and its age key read every secret; only a root can sign the admin list.
  # 1. validate keys
  # 2. remember the age key being replaced
  # 3. save admin
  # 4. move / membership to the new age key

  local ssh_key=$1 age_key=${2:-} replaced_age_key is_same_age_key=false

  # 1. validate keys
  _is_ssh_public_key "$ssh_key" || _die 'invalid admin public key'
  _is_age_public_key "$age_key" || _die 'invalid admin age public key'

  # 2. remember the age key being replaced
  replaced_age_key=$(_admin_age_key "$ssh_key")

  # 3. save admin
  _save_record "/admins/$ssh_key" <<< "$age_key"

  # 4. move / membership to the new age key
  if [[ $replaced_age_key == "$age_key" ]]; then is_same_age_key=true; fi
  if [[ $is_same_age_key == true ]]; then return; fi
  _remove_root_membership_unless_admin "$replaced_age_key"
  add_member / "$age_key"
}

remove_admin() {
  # Revoke an admin's signing and read-all access; only a root can sign the admin list.
  # 1. validate key
  # 2. remember the admin's age key
  # 3. remove admin
  # 4. drop / membership of its age key

  local ssh_key=$1 age_key

  # 1. validate key
  _is_ssh_public_key "$ssh_key" || _die 'invalid admin public key'

  # 2. remember the admin's age key
  age_key=$(_admin_age_key "$ssh_key")

  # 3. remove admin
  _save_record "/admins/$ssh_key" </dev/null

  # 4. drop / membership of its age key
  _remove_root_membership_unless_admin "$age_key"
}

list_admins() {
  # Print the admin SSH keys allowed to sign vaults besides the roots, with the age keys that read every secret.

  local record key

  while read -r record key; do
    if _is_admin_record "$record"; then echo "${record#/admins/} $key"; fi
  done < "$DIR/vault"
}

_is_ssh_public_key() {
  # Succeed for an SSH ed25519 public key body.

  [[ $1 =~ ^$SSH_KEY$ ]]
}

_admin_age_key() {
  # Print the age key recorded for an admin SSH key, if any.

  if [[ -f $DIR/vault ]]; then awk -v path="/admins/$1" '$1 == path { print $2 }' "$DIR/vault"; fi
}

_remove_root_membership_unless_admin() {
  # Drop an age key's / membership unless another admin still uses it; admins may share an age key.

  local age_key=$1 still_used

  [[ -n $age_key ]] || return 0

  still_used=$(list_admins | awk -v key="$age_key" '$2 == key')
  if [[ -z $still_used ]]; then remove_member / "$age_key"; fi
}

###############################
# secrets
###############################
publish() {
  # Encrypt a new secret for its readers and this signer, then publish the updated vault.
  # 1. validate secret path
  # 2. read and encrypt value
  # 3. save secret

  local path=$1 readers ciphertext

  # 1. validate secret path
  _is_secret_path "$path" || _die 'invalid secret path'
  _is_valid_token || _die 'invalid VAULTEMORT_TOKEN'

  # 2. read and encrypt value
  mapfile -t readers < <(_readers_of "$path" "$DIR/vault"; _own_age_key)
  ciphertext=$(_read_value_to_publish | _encrypt_for "${readers[@]}")

  # 3. save secret
  _save_record "/secrets$path" <<< "$ciphertext"
}

delete_secret() {
  # Remove a secret and publish the updated vault.
  # 1. validate secret path
  # 2. remove secret record

  local path=$1

  # 1. validate secret path
  _is_secret_path "$path" || _die 'invalid secret path'

  # 2. remove secret record
  _save_record "/secrets$path" </dev/null
}

get() {
  # Decrypt a stored secret and write its value to stdout.
  # 1. validate secret path
  # 2. find secret record
  # 3. decrypt stored value
  # 4. report missing secret

  local path=$1 record ciphertext

  # 1. validate secret path
  _is_secret_path "$path" || _die 'invalid secret path'

  # 2. find secret record
  while read -r record ciphertext; do
    if [[ $record == "/secrets$path" ]]; then

      # 3. decrypt stored value
      _decrypt_secret "$ciphertext"
      return
    fi
  done < "$DIR/vault"

  # 4. report missing secret
  _die 'secret not found'
}

_readers_of() {
  # Print the age keys of members whose paths contain the secret.
  # 1. skip a missing vault
  # 2. select members

  local secret_folder=${1%/*} records=$2 record key member_path

  # 1. skip a missing vault
  [[ -f $records ]] || return 0

  # 2. select members
  while read -r record key; do
    if ! _is_member_record "$record"; then continue; fi

    member_path=${record#/keys}
    if _is_within "$secret_folder" "${member_path%/*}"; then echo "$key"; fi
  done < "$records"
}

_is_secret_path() {
  # Succeed for /FOLDER/.../NAME, where NAME is a valid environment variable name.

  [[ $1 =~ $SECRET_PATH_PATTERN ]]
}

_encrypt_for() {
  # Encrypt stdin for the given age keys and write it base64 encoded.

  local recipients=() key

  while read -r key; do recipients+=(--recipient "$key"); done < <(printf '%s\n' "$@" | sort -u)
  age "${recipients[@]}" | base64 -w0
}

_own_age_key() {
  # Print the age public key of this machine's identity.

  age-keygen -y <<< "AGE-SECRET-KEY-${VAULTEMORT_TOKEN##*.}"
}

_read_value_to_publish() {
  # Read a new secret from hidden terminal input or stdin.
  # 1. choose terminal or stdin
  # 2. read hidden terminal value
  # 3. pass piped bytes unchanged

  local value is_terminal_input=false

  # 1. choose terminal or stdin
  if [[ -t 0 ]]; then is_terminal_input=true; fi

  if [[ $is_terminal_input == true ]]; then

    # 2. read hidden terminal value
    IFS= read -rs -p 'Secret value: ' value || return 1
    echo >&2
    printf %s "$value"
  else

    # 3. pass piped bytes unchanged
    cat
  fi
}

_decrypt_secret() {
  # Decrypt an encoded secret with this machine's age identity.

  base64 -d <<< "$1" | age --decrypt --identity <(echo "AGE-SECRET-KEY-${VAULTEMORT_TOKEN##*.}")
}

###############################
# serf agent and event handlers
###############################
agent() {
  # Run a Serf agent with the Vaultemort event handler.
  # 1. build handler command
  # 2. start Serf
  # 3. forward shutdown and wait

  local handler serf_pid

  # 1. build handler command
  handler=$(printf '%q --dir %q handle >> /proc/%s/fd/2 2>&1' "$SELF" "$DIR" "$$")

  # 2. start Serf
  serf agent -event-handler="member-join,user:vaultemort=$handler" "$@" &
  serf_pid=$!

  # 3. forward shutdown and wait
  trap 'kill "$serf_pid"; wait "$serf_pid"' TERM INT HUP
  wait "$serf_pid"
}

handle() {
  # Dispatch a Serf event to its Vaultemort handler.

  case ${SERF_EVENT:-} in
    member-join) _handle_join ;;
    user) _handle_vault_event "$(cat)" ;;
  esac
}

_handle_join() {
  # Request or offer a vault when cluster membership grows.
  # 1. request vault on own join
  # 2. offer vault to joining peers

  local member is_own_join

  # 1. request vault on own join
  while IFS=$'\t' read -r member _; do
    is_own_join=false
    if [[ $member == "$SERF_SELF_NAME" ]]; then is_own_join=true; fi

    if [[ $is_own_join == true ]]; then
      serf event -coalesce=false vaultemort request >/dev/null
      echo "[vaultemort] requesting vault from peers" >&2
      return
    fi
  done

  # 2. offer vault to joining peers
  _broadcast_vault
}

_handle_vault_event() {
  # Answer a vault request or start a serialized download.
  # 1. answer vault requests
  # 2. prepare replica directory
  # 3. serialize background downloads with the receive lock

  local payload=$1 is_vault_request=false

  # 1. answer vault requests
  if [[ $payload == "request" ]]; then is_vault_request=true; fi

  if [[ $is_vault_request == true ]]; then
    _broadcast_vault
    return
  fi

  # 2. prepare replica directory
  mkdir -p "$DIR"
  chmod 700 "$DIR"

  # 3. serialize background downloads with the receive lock
  (
    flock 9
    _receive_vault "$payload"
  ) 9> "$DIR/.receive.lock" </dev/null &
}

###############################
# application runner
###############################
run() {
  # Run an application with readable secrets and restart it when their values change.
  # 1. prepare app lifecycle
  # 2. wait for first vault
  # 3. return when app exits
  # 4. load changed vault
  # 5. restart on changed values
  # 6. wait before next check

  local prefix=/secrets${1%/} command=$2 version loaded='' active='' environment=()
  local is_app_stopped is_app_started is_environment_changed is_vault_changed
  child=''

  # 1. prepare app lifecycle
  set -m
  export -n VAULTEMORT_TOKEN
  trap _stop_app EXIT
  trap 'exit 143' TERM INT HUP

  # 2. wait for first vault
  until [[ -f $DIR/vault ]]; do sleep 1; done

  while true; do

    # 3. return when app exits
    is_app_stopped=false
    if [[ -n $child ]] && ! _is_running "$child"; then is_app_stopped=true; fi

    if [[ $is_app_stopped == true ]]; then
      wait "$child"
      return
    fi

    # 4. load changed vault
    read -r _ version _ < "$DIR/vault"

    is_vault_changed=false
    if [[ $version != "$loaded" ]]; then is_vault_changed=true; fi

    if [[ $is_vault_changed == true ]]; then
      loaded=$version
      _load_environment "$prefix"
    fi

    # 5. restart on changed values
    is_app_started=false is_environment_changed=false
    if [[ -n $child ]]; then is_app_started=true; fi
    if [[ ${environment[*]} != "$active" ]]; then is_environment_changed=true; fi

    if [[ $is_app_started != true || $is_environment_changed == true ]]; then
      active=${environment[*]}

      if [[ $is_app_started == true ]]; then
        echo "[vaultemort] restarting app; readable secrets changed (vault $version)" >&2
      else
        echo "[vaultemort] starting app (vault $version)" >&2
      fi

      _stop_app

      _start_app "$command"
      child=$!
    fi

    # 6. wait before next check
    sleep 2
  done
}

_load_environment() {
  # Collect readable secrets under a prefix as environment assignments.
  # 1. reset environment
  # 2. select matching records
  # 3. skip unreadable secrets
  # 4. collect variable assignments

  local prefix=$1 record ciphertext value

  # 1. reset environment
  environment=()

  # 2. select matching records
  while read -r record ciphertext; do
    if ! _is_within "$record" "$prefix"; then continue; fi

    # 3. skip unreadable secrets
    if ! value=$(_decrypt_secret "$ciphertext" 2>/dev/null); then continue; fi

    # 4. collect variable assignments
    environment+=("${record##*/}=$value")
  done < "$DIR/vault"
}

_start_app() {
  # Start the application with its readable secrets exported.
  # 1. export readable secrets
  # 2. start app in background

  # 1. export readable secrets
  if [[ ${#environment[@]} -gt 0 ]]; then local -x "${environment[@]}"; fi

  # 2. start app in background
  /bin/sh -c "$1" &
}

_stop_app() {
  # Stop the application's process group and reap its child process.
  # 1. skip absent app
  # 2. request graceful shutdown
  # 3. wait up to thirty seconds
  # 4. kill remaining processes
  # 5. reap and clear app PID

  # 1. skip absent app
  [[ -n $child ]] || return 0

  # 2. request graceful shutdown
  kill -TERM -- "-$child" 2>/dev/null || true

  # 3. wait up to thirty seconds
  for _ in {1..30}; do
    _is_running "-$child" || break
    sleep 1
  done

  # 4. kill remaining processes
  kill -KILL -- "-$child" 2>/dev/null || true

  # 5. reap and clear app PID
  wait "$child" 2>/dev/null || true
  child=''
}

###############################
# support
###############################
_lock_vault() {
  # Keep the descriptor in the caller's vault_lock variable; exiting its subshell also releases the lock.

  exec {vault_lock}> "$DIR/.vault.lock"
  flock "$vault_lock"
}

_unlock_vault() {
  # Release before spawning transfers, so background processes cannot keep the lock alive.

  flock -u "$vault_lock"
  exec {vault_lock}>&-
}

_save_record() (
  # Update a record, sign the new vault, and announce it to peers.
  # 1. validate identity token and read input
  # 2. prepare replica directory and lock vault updates
  # 3. prepare work directory
  # 4. replace selected record
  # 5. let a root signer read every secret
  # 6. re-encrypt secrets when their readers changed
  # 7. advance version
  # 8. re-sign the admin list when the signer is a root
  # 9. sign admins version, version and records
  # 10. assemble and verify vault
  # 11. install vault
  # 12. release lock before announcing vault

  local path=$1 value admins_version=0 previous=0 admins_signature='' version roots own_key
  local is_access_change=false is_root_signer=false is_root_member=false
  local vault_lock
  local signing_key=${VAULTEMORT_SIGNING_SSH_PK_PATH:-$HOME/.ssh/id_ed25519}
  signing_key=$(realpath -m "$signing_key")

  # 1. validate identity token and read input
  _is_valid_token || _die 'invalid VAULTEMORT_TOKEN'
  value=$(cat)

  # 2. prepare replica directory and lock vault updates
  mkdir -p "$DIR"
  chmod 700 "$DIR"
  _lock_vault

  # 3. prepare work directory
  # work stays global to this subshell so the EXIT trap still sees it after an error unwinds the function
  work=$(mktemp -d "$DIR/.write.XXXXXX")
  trap 'rm -rf "$work"' EXIT
  cd "$work"

  # 4. replace selected record
  touch records

  if [[ -f $DIR/vault ]]; then
    read -r admins_version previous admins_signature _ < "$DIR/vault"
    awk -v path="$path" 'NR > 1 && $1 != path' "$DIR/vault" > records
  fi

  if [[ -n $value ]]; then echo "$path $value" >> records; fi
  if _is_member_record "$path" || _is_admin_record "$path"; then is_access_change=true; fi

  # 5. let a root signer read every secret
  IFS=. read -ra roots <<< "${VAULTEMORT_TOKEN%.*}"
  own_key=$(_own_age_key)
  if _contains "$(_public_key_body "$signing_key")" "${roots[@]}"; then is_root_signer=true; fi
  if grep -q "^/keys/$own_key " records; then is_root_member=true; fi

  if [[ $is_root_signer == true && $is_root_member != true ]]; then
    echo "/keys/$own_key $own_key" >> records
    is_access_change=true
  fi
  sort -o records records

  # 6. re-encrypt secrets when their readers changed
  if [[ $is_access_change == true ]]; then _reencrypt_secrets records; fi

  # 7. advance version
  version=$(date +%s%N)
  if [[ $version -le $previous ]]; then version=$((previous + 1)); fi

  # 8. re-sign the admin list when the signer is a root
  if _is_admin_record "$path"; then admins_version=$version; fi

  if [[ $is_root_signer == true ]]; then
    echo "$admins_version" > admins-data
    awk '$1 ~ "^/admins/"' records >> admins-data
    ssh-keygen -Y sign -q -n vaultemort-admins -f "$signing_key" < admins-data > admins.sig
    admins_signature=$(base64 -w0 admins.sig)
  fi

  # 9. sign admins version, version and records
  echo "$admins_version $version" > signed-data
  cat records >> signed-data
  ssh-keygen -Y sign -q -n vaultemort -f "$signing_key" < signed-data > vault.sig

  # 10. assemble and verify vault
  echo "$admins_version $version $admins_signature $(base64 -w0 vault.sig)" > vault
  cat records >> vault
  _verify_vault vault

  # 11. install vault
  mv vault "$DIR/vault"
  echo "[vaultemort] published vault version $version ($path)" >&2

  # 12. release lock before announcing vault
  _unlock_vault
  _broadcast_vault
)

_reencrypt_secrets() {
  # Re-encrypt every secret in a records file for its current readers.
  # 1. read each record
  # 2. re-encrypt readable secrets
  # 3. keep secrets this signer cannot read
  # 4. write records

  local records=$1 record value readers ciphertext lines=() index

  # 1. read each record
  mapfile -t lines < "$records"

  for index in "${!lines[@]}"; do
    read -r record value <<< "${lines[index]}"
    if _is_secret_record "$record"; then

      # 2. re-encrypt readable secrets
      mapfile -t readers < <(_readers_of "${record#/secrets}" "$records")
      if ciphertext=$(_decrypt_secret "$value" 2>/dev/null | _encrypt_for "${readers[@]}"); then
        value=$ciphertext
      else

        # 3. keep secrets this signer cannot read
        echo "[vaultemort] kept ${record#/secrets} unchanged; this signer cannot read it, publish it again to re-encrypt" >&2
      fi
    fi

    lines[index]="$record $value"
  done

  # 4. write records
  if [[ ${#lines[@]} -gt 0 ]]; then printf '%s\n' "${lines[@]}" > "$records"; fi
}

_public_key_body() {
  # Print the SSH public key body of a private key, or of a public key used with ssh-agent.

  local type body is_public_key_file=false

  read -r type body _ < "$1"
  if [[ $type == "ssh-ed25519" ]]; then is_public_key_file=true; fi

  if [[ $is_public_key_file == true ]]; then
    echo "$body"
  else
    ssh-keygen -y -f "$1" | cut -d' ' -f2
  fi
}

_contains() {
  # Succeed when the first argument equals any of the others.

  local needle=$1 item
  shift

  for item in "$@"; do
    if [[ $item == "$needle" ]]; then return 0; fi
  done
  return 1
}

_verify_vault() {
  # Verify the root signature over the admin list, then the root or admin signature over the vault.
  # 1. validate identity token
  # 2. read header, root keys and records
  # 3. verify root signature over admins version and admins
  # 4. trust listed admins
  # 5. verify root or admin signature over admins version, version and records

  local file=$1 admins_version version admins_signature vault_signature roots record key

  # 1. validate identity token
  _is_valid_token || _die 'invalid VAULTEMORT_TOKEN'

  # 2. read header, root keys and records
  read -r admins_version version admins_signature vault_signature < "$file"
  IFS=. read -ra roots <<< "${VAULTEMORT_TOKEN%.*}"
  tail -n +2 "$file" > records

  # 3. verify root signature over admins version and admins
  printf 'vaultemort ssh-ed25519 %s\n' "${roots[@]}" > allowed-signers
  echo "$admins_version" > admins-data
  awk '$1 ~ "^/admins/"' records >> admins-data
  base64 -d <<< "$admins_signature" > admins.sig
  ssh-keygen -Y verify -I vaultemort -n vaultemort-admins -f allowed-signers -s admins.sig < admins-data >/dev/null 2>&1 \
    || _die 'rejected vault: its admin list has no valid root signature'

  # 4. trust listed admins
  while read -r record key; do
    if _is_admin_record "$record"; then echo "vaultemort ssh-ed25519 ${record#/admins/}" >> allowed-signers; fi
  done < records

  # 5. verify root or admin signature over admins version, version and records
  base64 -d <<< "$vault_signature" > vault.sig
  echo "$admins_version $version" > signed-data
  cat records >> signed-data
  ssh-keygen -Y verify -I vaultemort -n vaultemort -f allowed-signers -s vault.sig < signed-data >/dev/null 2>&1 \
    || _die 'rejected vault: no valid signature from a root or a listed admin'
}

_is_valid_token() {
  # Succeed when VAULTEMORT_TOKEN holds root SSH key bodies and an age private key.

  [[ ${VAULTEMORT_TOKEN:-} =~ $TOKEN_PATTERN ]]
}

_is_within() {
  # Succeed when a path equals a prefix or lies below it by whole segments.

  local path=$1 prefix=$2

  [[ $path == "$prefix" || $path == "$prefix"/* ]]
}

_is_newer_vault() {
  # Succeed when the first vault outranks the second: a newer admin list wins, then a newer version.
  # 1. read both headers
  # 2. compare admins versions, then versions

  local received_admins_version received installed_admins_version=0 installed=0

  # 1. read both headers
  read -r received_admins_version received _ < "$1"
  if [[ -f $2 ]]; then read -r installed_admins_version installed _ < "$2"; fi

  # 2. compare admins versions, then versions
  [[ $received_admins_version -gt $installed_admins_version ]] && return 0
  [[ $received_admins_version -eq $installed_admins_version && $received -gt $installed ]]
}

_is_member_record() {
  # Succeed for a /keys/PATH/AGE_KEY membership record.

  [[ $1 == "/keys/"* ]]
}

_is_admin_record() {
  # Succeed for an /admins/SSH_KEY admin record.

  [[ $1 == "/admins/"* ]]
}

_is_secret_record() {
  # Succeed for a /secrets/PATH/NAME secret record.

  [[ $1 == "/secrets/"* ]]
}

_is_running() {
  # Succeed while a process, or a process group given as -PGID, still exists.

  kill -0 -- "$1" 2>/dev/null
}

_is_serf_running() {
  # Succeed when a Serf agent answers on SERF_RPC_ADDR.

  serf members >/dev/null 2>&1
}

_broadcast_vault() {
  # Share the current vault through a background sendme transfer.
  # 1. check vault and Serf
  # 2. pin shared vault file
  # 3. serve in background

  local share

  # 1. check vault and Serf
  [[ -f $DIR/vault ]] || return 0
  _is_serf_running || return 0

  # 2. pin shared vault file
  share=$(mktemp -d "$DIR/.send.XXXXXX")
  ln "$DIR/vault" "$share/vault"

  # 3. serve in background
  _serve_vault "$share" </dev/null >/dev/null &
  echo "[vaultemort] serving vault to peers in the background for up to $SERVE_TIMEOUT" >&2
}

_serve_vault() (
  # Serve a pinned vault briefly and announce its receive ticket.
  # 1. prepare cleanup
  # 2. bind to this node's Serf address
  # 3. serve vault and announce ticket

  local bind=()
  share=$1

  # 1. prepare cleanup
  trap 'rm -rf "$share"' EXIT
  cd "$share"

  # 2. bind to this node's Serf address
  mapfile -t bind < <(_sendme_bind_flags)

  # 3. serve vault and announce ticket
  timeout "$SERVE_TIMEOUT" sendme send vault --relay disabled --ticket-type addresses --no-progress "${bind[@]}" 2>&1 | _announce_ticket
)

_sendme_bind_flags() {
  # Print the sendme flag that binds to this node's Serf address, so tickets carry an address peers can reach.
  # 1. find own Serf name
  # 2. find own Serf address
  # 3. print IPv6 or IPv4 bind flag

  local name address

  # 1. find own Serf name
  name=$(serf info | awk '/^agent:/ { agent = 1; next } agent && $1 == "name" { print $3; exit }')
  [[ -n $name ]] || return 0

  # 2. find own Serf address
  address=$(serf members -name="^${name}\$" | awk '{ print $2; exit }')
  address=${address%:*}

  # 3. print IPv6 or IPv4 bind flag
  case $address in
    \[*\]) printf '%s\n' --magic-ipv6-addr "$address:0" ;;
    ?*) printf '%s\n' --magic-ipv4-addr "$address:0" ;;
  esac
}

_announce_ticket() {
  # Broadcast receive tickets found in sendme output.
  # 1. read sendme output
  # 2. broadcast receive ticket

  local program action ticket is_ticket_line

  # 1. read sendme output
  while read -r program action ticket; do
    is_ticket_line=false
    if [[ $program == "sendme" && $action == "receive" ]]; then is_ticket_line=true; fi

    if [[ $is_ticket_line == true ]]; then

      # 2. broadcast receive ticket
      serf event -coalesce=false vaultemort "$ticket"
      echo "[vaultemort] broadcast vault ticket" >&2
    fi
  done
}

_receive_vault() (
  # Download a signed vault and install it only if its version is newer.
  # 1. prepare download directory
  # 2. download and verify vault
  # 3. lock vault updates after the download
  # 4. compare signed admins versions, then versions
  # 5. install newer vault; the lock is released when this subshell exits

  local ticket=$1 received vault_lock

  # 1. prepare download directory
  work=$(mktemp -d "$DIR/.receive.XXXXXX")
  trap 'rm -rf "$work"' EXIT
  cd "$work"

  # 2. download and verify vault
  echo "[vaultemort] receiving vault" >&2
  timeout 20s sendme receive "$ticket" --relay disabled --no-progress >/dev/null 2>&1
  _verify_vault vault

  # 3. lock vault updates after the download
  _lock_vault

  # 4. compare signed admins versions, then versions
  _is_newer_vault vault "$DIR/vault" || return 0

  # 5. install newer vault; the lock is released when this subshell exits
  read -r _ received _ < vault
  mv vault "$DIR/vault"
  echo "[vaultemort] installed vault version $received" >&2
)

###############################
# entry point
###############################
main "$@"
