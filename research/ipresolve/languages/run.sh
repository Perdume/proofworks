#!/usr/bin/env bash
# Language validators vs glibc/musl over the ipresolve corpus. Needs python3,
# go, node and rustc; not part of any gate. Output: research/ipresolve/LANGUAGES.txt
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
corpus="$here/../../../crates/ipresolve/tests/corpus"
tmp="$(mktemp -d)"
python3 -I "$here/check.py" "$corpus/glibc.tsv" > "$tmp/py.jsonl"
(cd "$tmp" && cp "$here/check.go" . && GOFLAGS=-mod=mod go run check.go "$corpus/glibc.tsv") > "$tmp/go.jsonl"
node "$here/check.js" "$corpus/glibc.tsv" > "$tmp/node.jsonl"
rustc -O --edition 2021 -o "$tmp/rust_std" "$here/rust_std.rs"
"$tmp/rust_std" "$corpus/glibc.tsv" > "$tmp/rust.jsonl"
{
  echo "python $(python3 -c 'import sys; print(sys.version.split()[0])'), $(go version | cut -d' ' -f3), node $(node --version), $(rustc --version | cut -d' ' -f1-2)"
  echo
  python3 -I "$here/compare.py" "$corpus" "$tmp/py.jsonl" "$tmp/go.jsonl" "$tmp/node.jsonl" "$tmp/rust.jsonl"
} | tee "$here/../LANGUAGES.txt"
rm -rf "$tmp"
