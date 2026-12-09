#!/usr/bin/env bash
# Both checkers must reject a certificate with one field changed:
#   research/fastdate/javatime/tamper.sh FASTDATE_BINARY CERT [--python-all]
# The Rust checker sees all four edits; the Python checker (5 s per full run) sees
# the first two, which it rejects early, unless --python-all. The second edit is
# yearEst's +591 changed to +592, a constant under which the code would still be
# right (javatime-mutants): the certificate is tied to the constants Java uses.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$1
CERT=$2
TMP=$(mktemp)
trap 'rm -f "$TMP"' EXIT

edits=(
  's/^const_year_est_add = .*/const_year_est_add = 592/'
  's/^j1_epoch_days = .*/j1_epoch_days = -365243219163 ..= 365241780471/'
  's/^j2_outputs_sha256_jdk21 = 0/j2_outputs_sha256_jdk21 = 1/'
  's/^leap_tests = \(.*\): 0 mismatches/leap_tests = \1: 1 mismatches/'
)
py_edits=2
[ "${3:-}" = "--python-all" ] && py_edits=${#edits[@]}
i=0
for e in "${edits[@]}"; do
  i=$((i + 1))
  sed "$e" "$CERT" > "$TMP"
  if cmp -s "$TMP" "$CERT"; then echo "javatime: tamper edit '$e' changed nothing"; exit 1; fi
  if "$BIN" check-javatime "$TMP" > /dev/null 2>&1; then echo "javatime: Rust checker accepted '$e'"; exit 1; fi
  if [ $i -le $py_edits ] && python3 "$HERE/check_javatime.py" "$TMP" > /dev/null 2>&1; then
    echo "javatime: Python checker accepted '$e'"; exit 1
  fi
done
echo "javatime: tampered certificates rejected: Rust checker 4 of 4 edits (constant, range, output digest, leap verdict), Python checker $py_edits of 4"
