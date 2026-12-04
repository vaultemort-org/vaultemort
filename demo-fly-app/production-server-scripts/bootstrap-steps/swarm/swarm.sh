#!/bin/sh

export VAULTEMORT_DIR=/var/lib/vaultemort
install -d -m 0700 "$VAULTEMORT_DIR"

./production-server-scripts/observe.sh boot-env

case $VAULTEMORT_ROLE in
  app)
    SERF_PEER=state
    worker_token=${VAULTEMORT_TOKEN_APP:-}
    ;;
  state)
    SERF_PEER=app
    worker_token=${VAULTEMORT_TOKEN_STATE:-}
    ;;
esac
unset VAULTEMORT_TOKEN_APP VAULTEMORT_TOKEN_STATE VAULTEMORT_TOKEN

start_service vault-watch './production-server-scripts/observe.sh vault'

if [ -n "$worker_token" ]; then
  VAULTEMORT_TOKEN=$worker_token
  export SERF_PEER VAULTEMORT_TOKEN
  # shellcheck disable=SC2016 # Expand variables in the runit service script.
  start_service swarm 'vaultemort agent \
    -node="$VAULTEMORT_ROLE-${FLY_MACHINE_ID:?}" \
    -bind="[${FLY_PRIVATE_IP:?}]:7946" \
    -retry-join="$SERF_PEER.process.${FLY_APP_NAME:?}.internal:7946" \
    -retry-interval=3s -retry-max=0 -log-level=warn'
  start_service vault-env 'vaultemort run /vaultemort/ "./production-server-scripts/observe.sh vault-env"'
  unset VAULTEMORT_TOKEN SERF_PEER
fi
unset worker_token
