#!/usr/bin/env bash
# Install the pinned TOML parsers tomlguard's record, survey and findings run.
# Needs python3 + pip, node + npm, go, cargo, and network on the first run.
set -euo pipefail
cd "$(dirname "$0")"
want="tomli==2.5.0 tomlkit==0.15.3 toml==0.10.2"
stamp=py/site/.pinned
if [ "$(cat "$stamp" 2>/dev/null)" != "$want" ]; then
  rm -rf py/site
  python3 -m pip install --quiet --disable-pip-version-check --target py/site $want 2>&1 | grep -v 'Running pip as the' || true
  echo "$want" > "$stamp"
fi
(cd node && [ -d node_modules ] || npm ci --no-audit --no-fund --silent)
(cd go && go build -o driver .)
(cd rust && cargo build --release --quiet)
echo "oracles: python (tomllib, $want), node (package-lock.json), go (go.sum), rust (Cargo.lock) ready"
