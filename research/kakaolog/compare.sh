#!/usr/bin/env bash
# Compare the Rust reader with the independent Python oracle (oracle.py) on
# the committed fixtures and on synthetic exports with pasted chats, in every
# format. Used by `make verify-full` of crates/kakaolog.
#
#   compare.sh KAKAOLOG_BINARY [SEEDS]
set -euo pipefail
bin="$1"
seeds="${2:-12}"
here="$(cd "$(dirname "$0")" && pwd)"
data="$here/../../crates/kakaolog/tests/data"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Rust table without the doubt column and the encoding line, as the oracle writes it.
rust_table() {
  "$bin" --tsv "$1" | grep -v '^# encoding:' | awk -F'\t' 'BEGIN{OFS="\t"} /^#/ {print; next} {print $1,$2,$3,$4,$5,$6,$8}'
}

n=0
fail=0
check() {
  local f="$1"
  n=$((n + 1))
  if ! diff -q <(rust_table "$f") <(python3 -I "$here/oracle.py" "$f") >/dev/null; then
    echo "kakaolog oracle: MISMATCH on $f" >&2
    diff <(rust_table "$f") <(python3 -I "$here/oracle.py" "$f") | head -20 >&2
    fail=1
  fi
}

for f in "$data"/*.txt "$data"/*.csv; do
  check "$f"
done
msgs=0
for fmt in pc-ko pc-en android-ko android-en ios-ko ios-en mobile-ko-dash csv; do
  for seed in $(seq 1 "$seeds"); do
    paste=$( [ $((seed % 3)) -eq 0 ] && echo block || echo quote )
    out="$tmp/$fmt-$seed.txt"
    "$bin" synth --format "$fmt" --messages 1500 --seed "$seed" --paste "$paste" --rate 30 > "$out"
    msgs=$((msgs + 1500))
    check "$out"
  done
done
if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "kakaolog oracle: Python re/csv reader agrees with the Rust reader on $n files ($msgs synthetic messages with pasted chats, 11 fixtures)"
