#!/usr/bin/env bash
# Fetch the official CBOR test vectors (RFC 8949 Appendix A) into
# research/round33/cbor/suite/. Untrusted downloaded data: it lands in its own
# directory and is only read as data by gen.py (run with python3 -I).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="$HERE/suite"
mkdir -p "$DEST"
. "$HERE/../../../scripts/oracle-pins.env"   # pinned upstream commit
curl -fsSL "https://raw.githubusercontent.com/${SUITE_CBOR%@*}/${SUITE_CBOR#*@}/appendix_a.json" \
  -o "$DEST/appendix_a.json"
echo "done -> $DEST/appendix_a.json"
