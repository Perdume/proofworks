#!/usr/bin/env bash
# Builds the Rust-ecosystem differential harness (unicode-normalization and
# ICU4X icu_normalizer from crates.io, exact versions) in /tmp/unorm-oracle.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../../.." && pwd)"
out=/tmp/unorm-oracle
mkdir -p "$out/src"
sed "s#UNORM_PATH#$repo/crates/unorm#" "$here/Cargo.toml.txt" > "$out/Cargo.toml"
cp "$here/main.rs" "$out/src/main.rs"
(cd "$out" && cargo build -q --release)
echo "built $out/target/release/unorm-oracle"
