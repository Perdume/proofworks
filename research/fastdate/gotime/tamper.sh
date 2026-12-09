#!/usr/bin/env bash
# Both checkers must reject a certificate with one field changed:
#   research/fastdate/gotime/tamper.sh FASTDATE_BINARY CERT [--python-all]
# The Rust checker sees all four edits; the Python checker (5 s per full run) sees
# the first two, which it rejects early, unless --python-all.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$1
CERT=$2
TMP=$(mktemp)
trap 'rm -f "$TMP"' EXIT

edits=(
  's/^k1_days = 0 ..= .*/k1_days = 0 ..= 4611686018427387904/'
  's/^const_cyear_mul = .*/const_cyear_mul = 2939746/'
  's/^t1_unix_seconds = -9223372028741760000/t1_unix_seconds = -9223372028741760001/'
  's/^t2_pre_epoch_correct = .*/t2_pre_epoch_correct = 1/'
)
py_edits=2
[ "${3:-}" = "--python-all" ] && py_edits=${#edits[@]}
i=0
for e in "${edits[@]}"; do
  i=$((i + 1))
  sed "$e" "$CERT" > "$TMP"
  if cmp -s "$TMP" "$CERT"; then echo "gotime: tamper edit '$e' changed nothing"; exit 1; fi
  if "$BIN" check-gotime "$TMP" > /dev/null 2>&1; then echo "gotime: Rust checker accepted '$e'"; exit 1; fi
  if [ $i -le $py_edits ] && python3 "$HERE/check_gotime.py" "$TMP" > /dev/null 2>&1; then
    echo "gotime: Python checker accepted '$e'"; exit 1
  fi
done
echo "gotime: tampered certificates rejected: Rust checker 4 of 4 edits (range, constant, Unix range, pre-epoch verdict), Python checker $py_edits of 4"
