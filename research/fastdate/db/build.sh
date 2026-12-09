#!/usr/bin/env bash
# Builds the harness in /tmp/fastdate-db (release) and, with --ubsan, /tmp/fastdate-db-ubsan.
# Offline: the only dependency is crates/fastdate (path), the C/C++ sources are committed.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
build() {
  local out=$1; shift
  mkdir -p "$out/src"
  sed "s#FASTDATE_PATH#$repo/crates/fastdate#" "$here/harness/Cargo.toml.txt" > "$out/Cargo.toml"
  cp "$here/harness/build.rs" "$out/build.rs"
  cp "$here/harness/main.rs" "$out/src/main.rs"
  (cd "$out" && env FASTDATE_DB_DIR="$here" "$@" cargo build -q --release --offline)
  echo "built $out/target/release/fastdate-db" >&2
}
build /tmp/fastdate-db
if [ "${1:-}" = "--ubsan" ]; then
  build /tmp/fastdate-db-ubsan FASTDATE_DB_UBSAN=1
fi
if [ "${1:-}" = "--gxx" ]; then
  build /tmp/fastdate-db-gxx FASTDATE_DB_CXX=g++
fi
