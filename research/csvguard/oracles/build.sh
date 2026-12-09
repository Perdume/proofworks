#!/usr/bin/env bash
# Build/install every csvguard oracle under research/csvguard/oracles/
# (bin/, node/node_modules/, rust/target/; all git-ignored).
# Needs go (>= 1.24), cargo, npm and Node.js v22, python3 with pandas, ruby with the csv
# gem, php; network access the first time (crates.io, npm).
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin
(cd go && go build -o ../bin/csv-go .)
(cd rust && cargo build --release -q && cp target/release/csv-oracle-rs ../bin/csv-rs)
(cd node && { [ -f package-lock.json ] && npm ci --silent --no-audit --no-fund || npm install --silent --no-audit --no-fund; })
echo "oracles: $(python3 --version), pandas $(python3 -c 'import pandas; print(pandas.__version__)'), go $(go env GOVERSION), node $(node --version), ruby $(ruby -e 'print RUBY_VERSION') csv $(ruby -rcsv -e 'print CSV::VERSION'), php $(php -r 'echo PHP_VERSION;'), bin: $(ls bin | tr '\n' ' ')"
