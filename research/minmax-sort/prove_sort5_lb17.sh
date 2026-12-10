#!/usr/bin/env bash
# DRAT chain for M(5) >= 17 (sorting 5 values needs at least 17 min/max ops), independent of msearch3:
#   1. base = the DRAT-certified rows of fsearch/TABLE.txt (certs/TABLE.cert): every row except the m = 5 rows
#      for ranks {2,4}, {2,3,4}, {1,2,3,4}, {2,3,4,5}, plus "5 10 13" ({2,4} >= 13, certified up to h = 12);
#   2. ranks {2,3,4} need 15 ops: "exactly h ops" refuted for h = 14..3 with restriction counting from base
#      (h = 14 is the hard one: kissat about 40 min, a 2.2 GB proof);
#   3. sort5 needs 17 ops: h = 16..5 refuted with base + "5 14 15" (each well under a second, because THR_1 and
#      THR_5 are constant on the care rows of {2,3,4}).
# Each line: ranks h status solve_s check_s cnf_sha256[:16] proof_sha256[:16] drat-trim. Proofs are deleted after
# the check. usage: prove_sort5_lb17.sh OUTDIR [SOLVER_TIMEOUT_S]   (KISSAT, DRATTRIM as in prove_table.sh)
set -euo pipefail
out="$1"; budget="${2:-7200}"
here="$(cd "$(dirname "$0")" && pwd)"
KISSAT="${KISSAT:-/tmp/kissat/build/kissat}"
DRATTRIM="${DRATTRIM:-/tmp/drat-trim/drat-trim}"
mkdir -p "$out"
grep -v -E '^5 (10|14|15|30) ' "$here/fsearch/TABLE.txt" | grep -v '^#' > "$out/base.txt"
echo "5 10 13   # ranks 2,4: DRAT-certified part only (h <= 12 refuted)" >> "$out/base.txt"
cp "$out/base.txt" "$out/chain.txt"; echo "5 14 15   # ranks 2,3,4: step 2 of this script" >> "$out/chain.txt"
one() {  # ranks h table
  local cnf="$out/c_$1_$2.cnf" prf="$out/c_$1_$2.drat" rc chk t0 t1 t2
  python3 "$here/sort_cnf.py" 5 "$2" --ranks "$1" --restrict "$3" -o "$cnf" 2>/dev/null
  t0=$(date +%s.%N); set +e; timeout "$budget" "$KISSAT" -q "$cnf" "$prf" > /dev/null 2>&1; rc=$?; set -e; t1=$(date +%s.%N)
  if [ "$rc" -ne 20 ]; then echo "$1 $2 NOT-REFUTED rc=$rc"; rm -f "$cnf" "$prf"; return 1; fi
  chk=$("$DRATTRIM" "$cnf" "$prf" -t 50000 2>&1 | tr "\r" "\n" | grep -aoE "^s (VERIFIED|NOT VERIFIED)" | head -1 || true)
  t2=$(date +%s.%N)
  printf '%s %s UNSAT %.2f %.2f %s %s %s\n' "$1" "$2" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
    "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk"
  rm -f "$cnf" "$prf"
}
for h in $(seq 14 -1 3); do one 2,3,4 "$h" "$out/base.txt"; done
for h in $(seq 16 -1 5); do one 1,2,3,4,5 "$h" "$out/chain.txt"; done
