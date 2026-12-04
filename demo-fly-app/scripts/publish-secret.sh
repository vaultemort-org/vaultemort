#!/bin/bash
# usage: publish-secret.sh <SECRET_PATH> <VALUE>
set -euo pipefail

[[ -n ${VAULTEMORT_TOKEN:-} ]] || { echo 'VAULTEMORT_TOKEN is not set' >&2; exit 1; }
[[ -r ${VAULTEMORT_SIGNING_SSH_PK_PATH:-} ]] || { echo 'VAULTEMORT_SIGNING_SSH_PK_PATH is not a readable SSH private key' >&2; exit 1; }

wireguard_peer=vaultemort-publish-$(date +%s)

echo "* joining Fly's private network as $wireguard_peer"
fly wireguard create personal nrt "$wireguard_peer" /tmp/wg0.conf > /tmp/wireguard.log 2>&1 \
  || { cat /tmp/wireguard.log >&2; exit 1; }
wg-quick up /tmp/wg0.conf > /tmp/wireguard.log 2>&1 \
  || { cat /tmp/wireguard.log >&2; exit 1; }


echo '* starting the agent on the tunnel address and joining the mesh'
vaultemort --dir /tmp/vaultemort agent -iface=wg0 -join=vaultemort.internal:7946 \
  -log-level=warn > /tmp/vaultemort-agent.log 2>&1 &
agent_pid=$!


echo '* waiting for the latest vault from peers'
until [[ -f /tmp/vaultemort/vault ]]; do
  kill -0 "$agent_pid" 2>/dev/null || { cat /tmp/vaultemort-agent.log >&2; exit 1; }
  sleep 1
done


echo "* publishing $1"
printf %s "$2" | vaultemort --dir /tmp/vaultemort publish "$1"

for seconds_left in {60..1..10}; do
  echo "* workers download the vault from here; closing the tunnel in ${seconds_left}s"
  sleep 10
done


echo '* stopping the agent'
kill "$agent_pid"
wait "$agent_pid" 2>/dev/null || true


echo '* cleaning up the tunnel'
wg-quick down /tmp/wg0.conf > /tmp/wireguard.log 2>&1 \
  || { cat /tmp/wireguard.log >&2; exit 1; }
fly wireguard remove personal "$wireguard_peer" > /tmp/wireguard.log 2>&1 \
  || { cat /tmp/wireguard.log >&2; exit 1; }
