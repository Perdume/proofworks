#!/usr/bin/env bash
# Builds the oracle harness in /tmp/fastdate-oracle (chrono, jiff, time, humantime,
# httpdate, fasttime) and the Go checker in /tmp/fastdate-oracle-go.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
out=/tmp/fastdate-oracle
mkdir -p "$out/src"
sed "s#FASTDATE_PATH#$repo/crates/fastdate#" "$here/Cargo.toml.txt" > "$out/Cargo.toml"
cp "$here/main.rs" "$out/src/main.rs"
cp "$repo/crates/fastdate/tests/common/streams.rs" "$out/src/streams.rs"
(cd "$out" && cargo build -q --release)
mkdir -p /tmp/fastdate-oracle-go
cp "$here/conformance.go.txt" /tmp/fastdate-oracle-go/main.go
(cd /tmp/fastdate-oracle-go && { [ -f go.mod ] || go mod init fastdateoracle >/dev/null 2>&1; } && go build -o conformance .)
echo "built $out/target/release/fastdate-oracle and /tmp/fastdate-oracle-go/conformance"
