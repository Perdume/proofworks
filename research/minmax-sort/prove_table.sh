#!/usr/bin/env bash
# DRAT certificates for the exact-cost table (research/minmax-sort/fsearch/TABLE.txt), independent
# of the msearch code: for every entry "m mask value" and every h in [|J|, value-1], the CNF
# "exactly h min/max ops compute the ranks J of m values" (sort_cnf.py, with restriction counting
# from the table's *other* entries, METHOD.md R1) is refuted by kissat and the proof is checked by
# drat-trim. Entries are processed in file order, which lists smaller problems first.
# usage: prove_table.sh TABLE OUTDIR [MAX_M] [SOLVER_TIMEOUT_S]
set -euo pipefail
table="$1"; out="$2"; maxm="${3:-5}"; budget="${4:-3600}"
here="$(cd "$(dirname "$0")" && pwd)"
KISSAT="${KISSAT:-/tmp/kissat/build/kissat}"
DRATTRIM="${DRATTRIM:-/tmp/drat-trim/drat-trim}"
mkdir -p "$out"
cert="$out/TABLE.cert"
[ -f "$cert" ] || echo "# m ranks h status solve_s check_s cnf_sha256 proof_sha256 drat-trim" > "$cert"
grep -v '^#' "$table" | while read -r m mask val rest; do
  [ "$m" -le "$maxm" ] || continue
  ranks=$(python3 -c "print(','.join(str(k) for k in range(1, $m + 1) if $mask >> (k - 1) & 1))")
  nk=$(echo "$ranks" | tr ',' '\n' | wc -l)
  for ((h = val - 1; h >= nk; h--)); do
    if grep -q "^$m $ranks $h UNSAT" "$cert"; then continue; fi
    cnf="$out/c_${m}_${mask}_${h}.cnf"; prf="$out/c_${m}_${mask}_${h}.drat"
    python3 "$here/sort_cnf.py" "$m" "$h" --ranks "$ranks" --restrict "$table" -o "$cnf" 2>/dev/null
    t0=$(date +%s.%N)
    set +e; timeout "$budget" "$KISSAT" -q "$cnf" "$prf" > /dev/null 2>&1; rc=$?; set -e
    t1=$(date +%s.%N)
    if [ "$rc" -ne 20 ]; then
      echo "$m $ranks $h NOT-REFUTED rc=$rc" | tee -a "$cert"; rm -f "$prf" "$cnf"; continue
    fi
    chk=$("$DRATTRIM" "$cnf" "$prf" -t 20000 2>&1 | tr "\r" "\n" | grep -aoE "^s (VERIFIED|NOT VERIFIED)" | head -1 || true)
    t2=$(date +%s.%N)
    printf '%s %s %s UNSAT %.2f %.2f %s %s %s\n' "$m" "$ranks" "$h" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
      "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk" | tee -a "$cert"
    rm -f "$prf" "$cnf"
  done
done
