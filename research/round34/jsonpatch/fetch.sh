#!/usr/bin/env bash
# Fetch the official json-patch/json-patch-tests suite (RFC 6902) into
# research/round34/jsonpatch/suite/. Untrusted downloaded data: it lands in its
# own directory and is only read as data by gen.py (run with python3 -I).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="$HERE/suite"
. "$HERE/../../../scripts/oracle-pins.env"   # pinned upstream commit
BASE="https://raw.githubusercontent.com/${SUITE_JSONPATCH%@*}/${SUITE_JSONPATCH#*@}"
mkdir -p "$DEST"
for f in tests.json spec_tests.json; do
  echo "fetch $f"
  curl -fsSL "$BASE/$f" -o "$DEST/$f"
done
echo "done -> $DEST"
