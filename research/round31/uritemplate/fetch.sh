#!/usr/bin/env bash
# Re-fetch the official uritemplate-test suite (RFC 6570) at the commit pinned
# in scripts/oracle-pins.env (SUITE_URITEMPLATE) into research/round31/uritemplate/.
# Untrusted downloaded data: it is only read as data by gen.py (python3 -I).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/../../../scripts/oracle-pins.env"   # pinned upstream commit
BASE="https://raw.githubusercontent.com/${SUITE_URITEMPLATE%@*}/${SUITE_URITEMPLATE#*@}"
for f in spec-examples.json spec-examples-by-section.json extended-tests.json negative-tests.json; do
  echo "fetch $f"
  curl -fsSL "$BASE/$f" -o "$HERE/$f"
done
echo "done -> $HERE"
