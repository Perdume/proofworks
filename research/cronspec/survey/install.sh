#!/bin/sh
# Install the surveyed libraries at the pinned versions (network once):
#   croniter 7.0.0           -> $PYLIB         (default /tmp/r2/py/lib)
#   cron-parser 5.10.7,
#   croner 11.1.0            -> $NODE_MODULES  (default /tmp/r2/node/node_modules)
#   gronx 1.20.15 adapter    -> $ORACLE_BIN    (default /tmp/r2/bin)
# robfig/cron and Quartz come from ../oracles/*/build.sh.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
PYLIB=${PYLIB:-/tmp/r2/py/lib}
NODE_MODULES=${NODE_MODULES:-/tmp/r2/node/node_modules}
[ -f "$PYLIB/croniter-7.0.0.dist-info/METADATA" ] || pip install -q --target "$PYLIB" croniter==7.0.0
NODE_DIR=$(dirname "$NODE_MODULES")
if ! grep -q '"version": "5.10.7"' "$NODE_MODULES/cron-parser/package.json" 2>/dev/null ||
   ! grep -q '"version": "11.1.0"' "$NODE_MODULES/croner/package.json" 2>/dev/null; then
  mkdir -p "$NODE_DIR"
  (cd "$NODE_DIR" && [ -f package.json ] || npm init -y >/dev/null; cd "$NODE_DIR" && npm install -s cron-parser@5.10.7 croner@11.1.0)
fi
[ -x "${ORACLE_BIN:-/tmp/r2/bin}/gronx_adapter" ] || "$HERE/gronx/build.sh"
echo "survey libraries ready: croniter 7.0.0, cron-parser 5.10.7, croner 11.1.0, gronx 1.20.15"
