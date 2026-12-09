#!/usr/bin/env bash
# Run research/hwpxwrite/oracle.py with python-hwpx 7.3.1: the installed one if
# it is that version, else a venv in /tmp/hwpxwrite-venv (pip, network once).
#   oracle.sh [--need] ARGS...   --need: exit 2 when python-hwpx cannot be had;
#                                without it, print "skipped" and exit 0.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
need=0
if [ "${1:-}" = "--need" ]; then need=1; shift; fi
py=python3
if ! python3 -c 'import hwpx,sys; sys.exit(0 if hwpx.__version__=="7.3.1" else 1)' 2>/dev/null; then
  venv=/tmp/hwpxwrite-venv
  if [ ! -x "$venv/bin/python" ] || ! "$venv/bin/python" -c 'import hwpx' 2>/dev/null; then
    if [ "$need" = 1 ]; then
      python3 -m venv "$venv" >/dev/null && "$venv/bin/pip" install -q python-hwpx==7.3.1 lxml==6.1.3 >/dev/null 2>&1 || {
        echo 'oracle: python-hwpx 7.3.1 could not be installed (pip, network)'; exit 2; }
    else
      echo 'oracle: skipped (python-hwpx 7.3.1 not installed; make verify-full installs it)'; exit 0
    fi
  fi
  py="$venv/bin/python"
fi
exec "$py" "$here/oracle.py" "$@"
