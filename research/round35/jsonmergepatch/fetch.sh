#!/usr/bin/env bash
# Install the npm json-merge-patch reference and regenerate the merge-patch
# oracle output (out.json) for RFC 7386. Needs network for `npm install`.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"
npm install
node probe.js > out.json
echo "done -> $HERE/out.json ($(wc -c < out.json) bytes)"
