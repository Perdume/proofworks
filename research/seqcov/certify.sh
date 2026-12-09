#!/usr/bin/env bash
# Re-derive the SAT certificates of research/seqcov (make verify-full in crates/seqcov).
#
#  1. SeqCAN(3, 9) >= 9: "8 rows cover every order of 3 of 9 events" is UNSAT
#     (row 0 = identity, rows 1..7 strictly lex increasing; sca_cnf.py). kissat
#     writes a DRAT proof, drat-trim checks it, the CNF hash must match
#     certs/n8v9.txt. (Brain et al. proved the value by ASP; this is an
#     independent check of the encoding against a known answer.)
#  2. Case B pieces of SeqCAN(3, 11) > 9: for each finished tight-pair case
#     (i, j) listed in certs/caseB.tsv, the CNF and cube hashes must match and
#     every region cube must be UNSAT with a DRAT proof that drat-trim accepts.
#     CASES="3_7" (default: the smallest finished case) or CASES=all (every
#     finished case; hours).
#
# Solvers: research/medianet/tools/build_solvers.sh (kissat, drat-trim; PREFIX=/tmp).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
PREFIX=${PREFIX:-/tmp}
KISSAT=${KISSAT:-$PREFIX/kissat/build/kissat}
DRATTRIM=${DRATTRIM:-$PREFIX/drat-trim/drat-trim}
if [ ! -x "$KISSAT" ] || [ ! -x "$DRATTRIM" ]; then
  PREFIX=$PREFIX bash "$ROOT/research/medianet/tools/build_solvers.sh"
fi
export KISSAT DRATTRIM
W=$(mktemp -d "${TMPDIR:-/tmp}/seqcov-cert.XXXXXX")
trap 'rm -rf "$W"' EXIT
sha() { sha256sum "$1" | cut -c1-16; }

# 1. SeqCAN(3,9) >= 9
python3 "$HERE/sca_cnf.py" 8 9 -o "$W/n8v9.cnf" 2>/dev/null
want=$(awk '$1=="cnf_sha256"{print $2}' "$HERE/certs/n8v9.txt")
got=$(sha "$W/n8v9.cnf")
[ "$got" = "$want" ] || { echo "n8v9.cnf hash $got, certs/n8v9.txt says $want"; exit 1; }
s=$(date +%s)
set +e; "$KISSAT" -q -n "$W/n8v9.cnf" "$W/n8v9.drat" > /dev/null; rc=$?; set -e
[ $rc = 20 ] || { echo "kissat says $rc on n8v9 (want 20 = UNSAT)"; exit 1; }
"$DRATTRIM" "$W/n8v9.cnf" "$W/n8v9.drat" -t 50000 | tr '\r' '\n' | grep -q '^s VERIFIED' \
  || { echo "drat-trim rejects the n8v9 proof"; exit 1; }
echo "cert: SeqCAN(3,9) >= 9 (8 rows UNSAT), CNF $got, DRAT verified in $(( $(date +%s) - s )) s"
rm -f "$W/n8v9.drat"

# 2. finished case-B pieces
CASES=${CASES:-"3_7"}
if [ "$CASES" = all ]; then CASES=$(awk -F'\t' '$1 !~ /^#/ && $1 != "case" && $6 == 0 {print $1}' "$HERE/certs/caseB.tsv"); fi
for c in $CASES; do
  line=$(awk -v c="$c" '$1==c' "$HERE/certs/caseB.tsv")
  [ -n "$line" ] || { echo "case $c is not in certs/caseB.tsv"; exit 1; }
  read -r _ ncubes cnf_want cubes_want _rest <<< "$line"
  i=${c%_*}; j=${c#*_}
  python3 "$HERE/sca_cnf.py" 9 11 --tight "$i" "$j" --tight-first -o "$W/b_$c.cnf" 2>/dev/null
  python3 "$HERE/case_b_cubes.py" "$W/b_$c.cnf.map" "$i" "$j" "$W/b_$c.cubes" 2>/dev/null
  [ "$(sha "$W/b_$c.cnf")" = "$cnf_want" ] || { echo "case $c: CNF hash differs"; exit 1; }
  [ "$(sha "$W/b_$c.cubes")" = "$cubes_want" ] || { echo "case $c: cube file hash differs"; exit 1; }
  [ "$(wc -l < "$W/b_$c.cubes")" = "$ncubes" ] || { echo "case $c: cube count differs"; exit 1; }
  : > "$W/jobs"
  for k in $(seq 1 "$ncubes"); do echo "$W/b_$c.cnf $W/b_$c.cubes $k" >> "$W/jobs"; done
  mkdir -p "$W/proofs"
  s=$(date +%s)
  bash "$HERE/run_cubes.sh" "$W/jobs" "$W/log_$c" "$(nproc)" 3600 "$W/proofs"
  ok=$(grep -c ' UNSAT-DRAT-OK ' "$W/log_$c" || true)
  [ "$ok" = "$ncubes" ] || { echo "case $c: only $ok of $ncubes cubes refuted with a verified proof"; grep -v UNSAT-DRAT-OK "$W/log_$c" | head; exit 1; }
  echo "cert: SCA(9;3,11) case B, tight pair ($i,$j): $ncubes/$ncubes region cubes UNSAT, DRAT verified ($(( $(date +%s) - s )) s)"
done
