#!/bin/bash

COMMAND=$1
shift
ARGS="$@"


case "$COMMAND" in
  shell)
    if [ -z "$ARGS" ]; then
      COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml run $([ -z "$NO_PORT" ] && echo '-p 3000:3000') --remove-orphans shell bash
    else
      COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml run $([ -z "$NO_PORT" ] && echo '-p 3000:3000') --remove-orphans shell "$ARGS"
    fi
    ;;

  fly-shell)
    COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml run --remove-orphans shell 'fly ssh console --config fly.production.toml --process-group state'
    ;;

  *)
    COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml up --build
    COMPOSE_MENU=0 docker compose -f ./scripts/support/dev-env-docker-compose.yml down
    ;;
esac
