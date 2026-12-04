#!/bin/sh
set -eu

cd "$(dirname "$0")/../.."
exec fly deploy --config demo-fly-app/fly.production.toml \
  --ha=false --remote-only --wg=false "$@"
