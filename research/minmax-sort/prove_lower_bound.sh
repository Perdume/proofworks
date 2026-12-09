#!/usr/bin/env bash
# Prove "sorting n values (or the ranks in RANKS) needs at least G min/max ops": refute
# "exactly h ops" for every h in [|ranks|, G-1] with DRAT proofs checked by drat-trim.
# usage: prove_lower_bound.sh N G OUTDIR [RANKS] [SOLVER_TIMEOUT_S]
set -euo pipefail
n="$1"; G="$2"; out="$3"; ranks="${4:-}"; budget="${5:-86400}"
here="$(cd "$(dirname "$0")" && pwd)"
KISSAT="${KISSAT:-/tmp/kissat/build/kissat}"
DRATTRIM="${DRATTRIM:-/tmp/drat-trim/drat-trim}"
mkdir -p "$out"
if [ -z "$ranks" ]; then ranks=$(seq -s, 1 "$n"); fi
nk=$(echo "$ranks" | tr ',' '\n' | wc -l)
tag="SORT${n}"; [ "$ranks" != "$(seq -s, 1 "$n")" ] && tag="SEL${n}_${ranks//,/-}"
cert="$out/${tag}_lb${G}.cert"
echo "# $tag lower bound $G (ranks $ranks): every h in [$nk, $((G-1))] refuted (research/minmax-sort/sort_cnf.py)" > "$cert"
echo "# columns: h  status  solve_s  check_s  cnf_sha256  proof_sha256  drat-trim" >> "$cert"
for ((h = G - 1; h >= nk; h--)); do
  cnf="$out/${tag}_g${h}.cnf"; prf="$out/${tag}_g${h}.drat"
  python3 "$here/sort_cnf.py" "$n" "$h" --ranks "$ranks" -o "$cnf" 2>/dev/null
  t0=$(date +%s.%N)
  set +e; timeout "$budget" "$KISSAT" -q "$cnf" "$prf" > "$out/${tag}_g${h}.log" 2>&1; rc=$?; set -e
  t1=$(date +%s.%N)
  if [ "$rc" -ne 20 ]; then
    echo "h=$h: solver exit $rc (10 = SAT, 20 = UNSAT, 124 = timeout)" >&2
    echo "$h  NOT-REFUTED(rc=$rc)" >> "$cert"; exit 1
  fi
  chk=$("$DRATTRIM" "$cnf" "$prf" -t 200000 2>&1 | tr "\r" "\n" | grep -aoE "^s (VERIFIED|NOT VERIFIED)" | head -1 || true)
  t2=$(date +%s.%N)
  printf '%s  UNSAT  %.2f  %.2f  %s  %s  %s\n' "$h" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
    "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk" | tee -a "$cert"
  [ "$chk" = "s VERIFIED" ] || { echo "proof check failed for h=$h" >&2; exit 1; }
  rm -f "$prf"
done
echo "$tag: all h < $G refuted and verified" | tee -a "$cert"
