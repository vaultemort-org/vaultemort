#!/bin/sh
set -eu
root=$(dirname "$(dirname "$(realpath "$0")")")
docker build --file "$root/test/Dockerfile" --tag vaultemort-rust-test "$root"
docker run --rm --network none vaultemort-rust-test
