#!/usr/bin/env bash
# Regenerate every generated file of urlguard from the pinned upstream
# inputs and require byte-identical output to what is checked in.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
crate="$here/../../crates/urlguard"
dl="${1:-/tmp/urlguard-dl}"
"$here/fetch.sh" "$dl" >/dev/null
tmp="$(mktemp -d)"
mkdir -p "$tmp/src/models" "$tmp/tests/data"
python3 -I "$here/gen_tables.py" "$dl" "$tmp" >/dev/null
python3 -I "$here/gen_corpus.py" "$dl" "$tmp" >/dev/null
python3 -E -P "$here/gen_idna2008.py" "$tmp" >/dev/null
for f in src/tables.rs src/models/py_tables.rs src/models/idna2008_tables.rs tests/data/wpt-urltestdata.tsv tests/data/wpt-idna.tsv tests/data/uts46-conformance.tsv; do
  cmp -s "$tmp/$f" "$crate/$f" || { echo "urlguard: $f differs from its generator output"; exit 1; }
done
# the differential inputs: the record's inputs are exactly gen_inputs.py's
python3 -I "$here/gen_inputs.py" "$dl/urltestdata.json" "$dl/urltestdata-javascript-only.json" "$tmp/inputs.tsv" 20000 1 >/dev/null
diff <(grep -v '^#' "$tmp/inputs.tsv" | cut -f1) <(grep -v '^#' "$crate/tests/data/oracle-record.tsv" | cut -f1) >/dev/null \
  || { echo "urlguard: oracle-record.tsv inputs differ from gen_inputs.py (seed 1, N 20000)"; exit 1; }
python3 -E -P "$here/gen_idna_inputs.py" "$crate" "$tmp/idna-inputs.tsv" 12000 1 >/dev/null
diff <(grep -v '^#' "$tmp/idna-inputs.tsv" | cut -f1) <(grep -v '^#' "$crate/tests/data/pyclients-idna-record.tsv" | cut -f1) >/dev/null \
  || { echo "urlguard: pyclients-idna-record.tsv inputs differ from gen_idna_inputs.py (seed 1, N 12000)"; exit 1; }
echo "urlguard: tables, conformance corpora and differential inputs regenerate byte for byte"
rm -rf "$tmp"
