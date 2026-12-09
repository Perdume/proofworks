#!/usr/bin/env bash
# Download the pinned upstream inputs of urlguard's generated files into $1
# (default /tmp/urlguard-dl). The generators check every sha256.
#   Unicode 18.0.0 UCD + UTS #46 data       -> src/tables.rs, tests/data/uts46-conformance.tsv
#   WPT url/resources (pinned by sha256)    -> tests/data/wpt-*.tsv, differential inputs
set -euo pipefail
d="${1:-/tmp/urlguard-dl}"
mkdir -p "$d"
U=https://www.unicode.org/Public/18.0.0
W=https://raw.githubusercontent.com/web-platform-tests/wpt/master/url/resources
get() { [ -s "$d/$2" ] || curl -fsS --retry 3 -o "$d/$2" "$1"; }
get "$U/idna/IdnaMappingTable.txt" IdnaMappingTable.txt
get "$U/idna/IdnaTestV2.txt" IdnaTestV2.txt
get "$U/ucd/UnicodeData.txt" UnicodeData.txt
get "$U/ucd/DerivedNormalizationProps.txt" DerivedNormalizationProps.txt
get "$U/ucd/extracted/DerivedJoiningType.txt" DerivedJoiningType.txt
get "$U/ucd/extracted/DerivedBidiClass.txt" DerivedBidiClass.txt
for f in urltestdata.json urltestdata-javascript-only.json IdnaTestV2.json toascii.json; do
  get "$W/$f" "$f"
done
echo "fetched into $d"
