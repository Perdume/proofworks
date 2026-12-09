#!/usr/bin/env bash
# Build/install every dotenv-canon oracle under research/dotenv-canon/oracles/
# (bin/, python/lib/, node/node_modules/; all git-ignored).
# Needs go (>= 1.24, fetches the 1.26 toolchain compose-go asks for), cargo, npm, pip,
# Node.js v22.23.5, and network access the first time.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin
(cd go && go build -o ../bin/env-go .)
(cd rust && cargo build --release -q && cp target/release/env-oracle-rs ../bin/env-rs)
(cd node && npm ci --silent --no-audit --no-fund)
[ -d python/lib/dotenv ] || python3 -m pip install -q --no-deps --target python/lib python-dotenv==1.2.4
echo "oracles: python-dotenv $(PYTHONPATH=python/lib python3 -c 'import dotenv.version as v; print(v.__version__)'), node $(node --version), bin: $(ls bin | tr '\n' ' ')"
