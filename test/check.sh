#!/bin/bash
set -euo pipefail

shellcheck vaultemort.sh test/run.sh test/check.sh
shellcheck -e SC2016 test/vaultemort.bats
unshare --net bash -c 'ip link set lo up && bats test/vaultemort.bats'
