#!/usr/bin/env bash
# Install the pinned CPython interpreters (pins.env) with uv, and check that
# python3 is the 3.13 line from 3.13.15 on (the python3.13.15 model's oracle).
#   research/robotsguard/oracle/pythons.sh
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/pins.env"
command -v uv >/dev/null || { echo "pythons.sh: uv not found (pip install -r $HERE/requirements.txt)" >&2; exit 2; }
uv python install "$PY_312" "$PY_3138" "$PY_3141" "$PY_3145" >/dev/null 2>&1 \
  || { echo "pythons.sh: uv python install $PY_312 $PY_3138 $PY_3141 $PY_3145 failed (network?)" >&2; exit 2; }
python3 -c 'import sys; v = sys.version_info; sys.exit(0 if (v[0], v[1]) == (3, 13) and v[2] >= 15 else 1)' \
  || { echo "pythons.sh: python3 is $(python3 -V 2>&1); the python3.13.15 model needs CPython 3.13.15 or later 3.13" >&2; exit 2; }
for v in "$PY_312" "$PY_3138" "$PY_3141" "$PY_3145"; do printf '%s ' "$(uv python find "$v")"; done
echo
