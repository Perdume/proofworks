#!/usr/bin/env bash
# Install the pinned oracle appliers used by oracles.py into $PG_ORACLES
# (default /tmp/r2, the same place as the round-2 probes). Needs network:
# npm, PyPI and crates.io. git 2.43 and GNU patch 2.7.6 come from the system.
set -euo pipefail
O="${PG_ORACLES:-/tmp/r2}"
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$O/node" "$O/py" "$O/rs/diffy-oracle/src"
if [ ! -f "$O/node/node_modules/diff/package.json" ] || ! grep -q '"version": "8.0.4"' "$O/node/node_modules/diff/package.json"; then
  (cd "$O/node" && npm init -y >/dev/null && npm install --no-audit --no-fund diff@8.0.4 >/dev/null)
fi
if ! PYTHONPATH="$O/py/lib" python3 -c 'import patch_ng, sys; sys.exit(patch_ng.__version__ != "1.19.1")' 2>/dev/null; then
  pip install -q --target "$O/py/lib" patch-ng==1.19.1
fi
cp "$here/diffy-oracle/Cargo.toml.txt" "$O/rs/diffy-oracle/Cargo.toml"
cp "$here/diffy-oracle/main.rs" "$O/rs/diffy-oracle/src/main.rs"
(cd "$O/rs/diffy-oracle" && cargo build -q --release)
echo "oracles ready in $O: git $(git --version | cut -d' ' -f3), GNU patch $(patch --version | head -1 | cut -d' ' -f3), jsdiff 8.0.4, patch-ng 1.19.1, diffy 0.4.2"
