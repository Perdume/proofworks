#!/usr/bin/env bash
# Builds the four research search programs into OUT (default
# ../../target/checksum-hd): hdsearch and hdfast (meet in the middle), crtlog (ECMA-style
# generators with small factors) and zech (primitive degree-64 generators, via
# GF(2^64) logarithms). No dependencies, plain rustc.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/../../target/checksum-hd}"
mkdir -p "$out"
for p in hdsearch crtlog zech hdfast; do
  if [ ! -x "$out/$p" ] || [ "$here/$p.rs" -nt "$out/$p" ]; then
    rustc -C opt-level=3 -C target-cpu=native -o "$out/$p" "$here/$p.rs"
  fi
done
echo "$out"
