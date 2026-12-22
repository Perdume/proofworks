#!/usr/bin/env bash
# Build/install every csvguard oracle under research/csvguard/oracles/
# (bin/, node/node_modules/, python/lib/, rust/target/; all git-ignored).
# Needs go (>= 1.24), cargo, npm and Node.js v22, python 3.13 with pip, ruby with the csv
# gem, php; network access the first time (crates.io, npm, PyPI).
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin
(cd go && go build -o ../bin/csv-go .)
(cd rust && cargo build --release -q && cp target/release/csv-oracle-rs ../bin/csv-rs)
(cd node && { [ -f package-lock.json ] && npm ci --silent --no-audit --no-fund || npm install --silent --no-audit --no-fund; })
# pandas and its dependencies, exactly as python/requirements.txt pins them.
want="$(grep -E '^[A-Za-z0-9_.-]+==' python/requirements.txt | tr '\n' ' ')"
if [ "$(cat python/lib/.pinned 2>/dev/null)" != "$want" ]; then
  rm -rf python/lib
  PIP_ROOT_USER_ACTION=ignore python3 -m pip install -q --disable-pip-version-check --no-deps --only-binary=:all: --target python/lib -r python/requirements.txt
  echo "$want" > python/lib/.pinned
fi
echo "oracles: $(python3 --version), pandas $(PYTHONPATH=python/lib python3 -c 'import pandas; print(pandas.__version__)'), go $(go env GOVERSION), node $(node --version), ruby $(ruby -e 'print RUBY_VERSION') csv $(ruby -rcsv -e 'print CSV::VERSION'), php $(php -r 'echo PHP_VERSION;'), bin: $(ls bin | tr '\n' ' ')"
