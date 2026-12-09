#!/usr/bin/env bash
# Builds the servo/rust-url `idna` differential harness in /tmp/idnaguard-oracle.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
out=/tmp/idnaguard-oracle
mkdir -p "$out/src"
sed "s#IDNAGUARD_PATH#$repo/crates/idnaguard#" "$here/Cargo.toml.txt" > "$out/Cargo.toml"
cp "$here/main.rs" "$out/src/main.rs"
(cd "$out" && cargo build -q --release)
echo "built $out/target/release/idnaguard-oracle"
