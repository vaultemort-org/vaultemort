#!/bin/sh
set -eu
root=$(dirname "$(realpath "$0")")
exec cargo run --quiet --locked --manifest-path "$root/Cargo.toml" --bin vaultemort -- "$@"
