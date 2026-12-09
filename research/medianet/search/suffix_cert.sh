#!/usr/bin/env bash
# OP-08: certify that the last L ops of a median program cannot be done with fewer ops on
# the values they read. Dumps the exact-g CNFs of suffix_probe.py for g = 1..L-1 (no dead
# gates, distinct values; every minimum circuit satisfies both, so refuting every g < L
# shows L is optimal), refutes each with kissat --unsat and a DRAT proof, checks the proof
# with drat-trim, prints one line per g (CNF hash, times, proof size, verdict) and deletes
# the proofs.
#
#   search/suffix_cert.sh PROGRAM.mm L [WORKDIR]     e.g. ../../../crates/medianet/kernels/median25.mm 10
set -euo pipefail
PROG=$1; L=$2; WD=${3:-$(mktemp -d)}
HERE=$(cd "$(dirname "$0")" && pwd)
KISSAT=${KISSAT:-/tmp/kissat/build/kissat}
DRATTRIM=${DRATTRIM:-/tmp/drat-trim/drat-trim}
mkdir -p "$WD"
DUMP=$WD python3 "$HERE/suffix_probe.py" "$PROG" "$L" 0 "$(seq -s, 1 $((L - 1)))" > /dev/null
ok=1
for g in $(seq 1 $((L - 1))); do
  f=$WD/suffix_L${L}_g$g
  s=$(date +%s.%N)
  rc=0; "$KISSAT" -q --unsat "$f.cnf" "$f.drat" > "$f.kout" 2>&1 || rc=$?
  m=$(date +%s.%N)
  "$DRATTRIM" "$f.cnf" "$f.drat" -t 40000 > "$f.dt" 2>&1 || true
  e=$(date +%s.%N)
  v=$(grep -o 's VERIFIED' "$f.dt" || echo "NOT VERIFIED")
  [ "$rc" = 20 ] && [ "$v" = "s VERIFIED" ] || ok=0
  printf "L=%s g=%s cnf=%s kissat=%s solve=%.1fs check=%.1fs drat_bytes=%s %s\n" "$L" "$g" \
    "$(sha256sum "$f.cnf" | cut -c1-16)" "$rc" "$(echo "$m - $s" | bc)" "$(echo "$e - $m" | bc)" \
    "$(stat -c %s "$f.drat")" "$v"
  rm -f "$f.drat"
done
[ $ok = 1 ] && echo "suffix L=$L: every g < $L refuted, all proofs VERIFIED" || { echo "suffix L=$L: NOT certified"; exit 1; }
