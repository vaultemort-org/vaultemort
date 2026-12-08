#!/bin/bash
set -euo pipefail

COMMAND=${1:-}
shift || true
ARGS="$*"

case "$COMMAND" in
  shell)
    if [ -z "$ARGS" ]; then
      COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml run --rm --remove-orphans $([ -n "${CI:-}" ] && echo '-T') shell bash
    else
      COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml run --rm --remove-orphans $([ -n "${CI:-}" ] && echo '-T') shell "$ARGS"
    fi
    ;;

  *)
    COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml up --build
    COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml down
    ;;
esac
