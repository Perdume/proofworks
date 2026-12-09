#!/usr/bin/env bash
# Install the pinned CPython interpreters of pins.env with uv, check that
# python3 is the 3.13 line (the repository pin, which runs gen.py), and print
# the paths of 3.11, 3.12, 3.14 and 3.15 on one line:
#   set -- $(research/globdiff/pythons.sh)
#   python3 -I gen.py ... --py311 "$1" --py312 "$2" --compare-python "$3" "$4"
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/pins.env"
command -v uv >/dev/null || { echo "pythons.sh: uv not found (pip install -r $HERE/requirements.txt)" >&2; exit 2; }
uv python install "$PY_311" "$PY_312" "$PY_314" "$PY_315" >/dev/null 2>&1 \
  || { echo "pythons.sh: uv python install $PY_311 $PY_312 $PY_314 $PY_315 failed (network?)" >&2; exit 2; }
python3 -c 'import sys; sys.exit(0 if sys.version_info[:2] == (3, 13) else 1)' \
  || { echo "pythons.sh: python3 is $(python3 -V 2>&1); gen.py records fnmatch, pathlib313, fullmatch and pyglob from CPython 3.13" >&2; exit 2; }
for v in "$PY_311" "$PY_312" "$PY_314" "$PY_315"; do printf '%s ' "$(uv python find "$v" 2>/dev/null)"; done
echo
