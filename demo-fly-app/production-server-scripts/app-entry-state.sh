#!/bin/sh
set -eu

export VAULTEMORT_ROLE=state
. ./production-server-scripts/bootstrap-steps/init.sh
. ./production-server-scripts/bootstrap-steps/swarm/swarm.sh
. ./production-server-scripts/bootstrap-steps/runit-wrapping-wait.sh
