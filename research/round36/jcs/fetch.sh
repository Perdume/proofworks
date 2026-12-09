#!/usr/bin/env bash
# Re-fetch the official RFC 8785 test vectors (cyberphone/json-canonicalization)
# and regenerate the ECMAScript number differential via node. Needs network.
# Untrusted downloaded data lands in suite/ and is only read as data by gen.py.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/../../../scripts/oracle-pins.env"   # pinned upstream commit
BASE="https://raw.githubusercontent.com/${SUITE_JCS%@*}/${SUITE_JCS#*@}/testdata"
mkdir -p "$HERE/suite/input" "$HERE/suite/output"
for f in arrays french structures unicode values weird; do
  curl -fsSL "$BASE/input/$f.json"  -o "$HERE/suite/input/$f.json"
  curl -fsSL "$BASE/output/$f.json" -o "$HERE/suite/output/$f.json"
done
node "$HERE/numbers.js" > "$HERE/numbers.tsv"
echo "done: $(ls "$HERE/suite/input" | wc -l) file pairs, $(wc -l < "$HERE/numbers.tsv") number cases"
