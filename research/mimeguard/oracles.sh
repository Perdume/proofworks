#!/usr/bin/env bash
# Rebuild the oracle record: the corpus (examples/corpus.rs) through real
# Go mime.ParseMediaType, Python email.message and Node util.MIMEType.
#
#   research/mimeguard/oracles.sh OUT.tsv
#
# Needs go, python3 and node. The header records their versions; a version
# change that changes any result shows up as a diff against the committed
# crates/mimeguard/tests/data/oracle-record.tsv in `make verify-full`.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
out="$1"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
(cd "$root" && cargo run -q --release -p mimeguard --example corpus) > "$tmp/corpus.txt"
(cd "$here/oracle_go" && GOFLAGS=-mod=mod GO111MODULE=off go run main.go) < "$tmp/corpus.txt" > "$tmp/go.txt"
python3 -I "$here/oracle_py.py" < "$tmp/corpus.txt" > "$tmp/py.txt"
node "$here/oracle_node.js" < "$tmp/corpus.txt" > "$tmp/node.txt"
n="$(wc -l < "$tmp/corpus.txt")"
for f in go py node; do
  [ "$(wc -l < "$tmp/$f.txt")" = "$n" ] || { echo "oracles: $f produced $(wc -l < "$tmp/$f.txt") lines for $n inputs" >&2; exit 1; }
done
{
  echo "# mimeguard oracle record: input, Go mime.ParseMediaType, Python email.message, Node util.MIMEType"
  echo "# $(go version | awk '{print $3}') / Python $(python3 -c 'import platform; print(platform.python_version())') / Node $(node --version)"
  paste "$tmp/corpus.txt" "$tmp/go.txt" "$tmp/py.txt" "$tmp/node.txt"
} > "$out"
echo "oracles: $n values through Go, Python and Node -> $out"
