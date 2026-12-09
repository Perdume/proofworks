#!/usr/bin/env bash
# Fetches the inputs of make_bounds.py into $1 (default: a temporary directory)
# and regenerates research/covarr/bounds.tsv. Colbourn's own pages
# (public.asu.edu/~ccolbou/src/tabby) sit behind a Cloudflare Access login and
# the Wayback Machine is blocked here, so the November 2024 snapshot is read
# from the living table, which carries it as its baseline (source S1).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dir="${1:-$(mktemp -d)}"
base=https://raw.githubusercontent.com/chrispbsmolen/ca-tools/main/table
for f in ca_frame.csv ca_table.csv; do curl -sSfL "$base/$f" -o "$dir/$f"; done
sha256sum "$dir/ca_frame.csv" "$dir/ca_table.csv"
python3 "$here/make_bounds.py" "$dir/ca_frame.csv" "$dir/ca_table.csv" > "$here/../bounds.tsv"
