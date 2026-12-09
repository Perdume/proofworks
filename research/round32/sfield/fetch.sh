#!/usr/bin/env bash
# Fetch the official httpwg/structured-field-tests suite (RFC 8941) into
# research/round32/sfield/suite/. Untrusted downloaded data: it lands in its
# own directory and is only ever read as data by gen.py (run with python3 -I).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="$HERE/suite"
. "$HERE/../../../scripts/oracle-pins.env"   # pinned upstream commit
BASE="https://raw.githubusercontent.com/${SUITE_SFIELD%@*}/${SUITE_SFIELD#*@}"
FILES=(
  item.json number.json string.json token.json binary.json boolean.json
  list.json dictionary.json examples.json key-generated.json large-generated.json
)
mkdir -p "$DEST"
for f in "${FILES[@]}"; do
  echo "fetch $f"
  curl -fsSL "$BASE/$f" -o "$DEST/$f"
done
echo "done -> $DEST"
