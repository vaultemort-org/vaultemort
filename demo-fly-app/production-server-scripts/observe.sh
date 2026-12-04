#!/bin/bash
set -euo pipefail

log() {
  printf '[vaultemort] %s %s %s\n' "$(date -u +%FT%TZ)" "$VAULTEMORT_ROLE" "$*"
}

case $1 in
  boot-env|vault-env)
    log "$1 names=$(compgen -e | LC_ALL=C sort | paste -sd, -)"
    if [[ $1 == vault-env ]]; then exec sleep infinity; fi
    ;;
  vault)
    previous=''
    log 'watching for a vault'

    while true; do
      if [[ -f $VAULTEMORT_DIR/vault ]]; then
        read -r admins_version version _ < "$VAULTEMORT_DIR/vault"

        if [[ $admins_version:$version != "$previous" ]]; then
          log "vault observed admins_version=$admins_version version=$version"
          previous=$admins_version:$version
        fi
      fi
      sleep 1
    done
    ;;
esac
