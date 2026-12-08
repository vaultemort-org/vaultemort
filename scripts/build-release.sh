#!/bin/sh
set -eu

TARGET="${1:-x86_64-unknown-linux-musl}"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"

version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
tag="v$version"

cargo build --release --locked --target "$TARGET" --bin vaultemort

rm -rf dist
mkdir -p dist

archive="vaultemort-${tag}-${TARGET}.tar.gz"
tar -czf "dist/$archive" -C "$TARGET_DIR/$TARGET/release" vaultemort
(cd dist && sha256sum "$archive" > SHA256SUMS.txt)

echo "built dist/$archive"
