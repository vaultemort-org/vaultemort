#!/bin/bash
set -euo pipefail

root=$(realpath "$(dirname "$0")/..")
docker build --file "$root/test/Dockerfile" --tag vaultemort-test "$root"
docker run --rm --network none --cap-add SYS_ADMIN --cap-add NET_ADMIN --security-opt seccomp=unconfined vaultemort-test
