#!/usr/bin/env bash
# Build every oracle into research/tarsync/oracles/bin/ (needs go, cargo, npm, network once).
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin
(cd go && go build -o ../bin/tar-go .)
(cd rust && cargo build --release -q && cp target/release/tar-oracle-rs ../bin/tar-rs)
(cd node && npm ci --silent --no-audit --no-fund)
tar --version | head -1
python3 --version
echo "oracles built: $(ls bin | tr '\n' ' ')"
