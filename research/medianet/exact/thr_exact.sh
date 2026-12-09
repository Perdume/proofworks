#!/usr/bin/env bash
# Exact monotone circuit size of THR_k^n (= min/max ops for the k-th largest of n values):
# refute "exactly h gates" for h = 1, 2, ... with CaDiCaL + LRAT (each proof checked by
# lrat-check from the drat-trim repository) until an h is satisfiable; decode that circuit and
# check it on all 2^n inputs.
# Writes OUT/THR<k>_<n>.cert with the hashes, timings and the circuit.
#
# usage: thr_exact.sh N K OUTDIR [SOLVER_TIMEOUT_S]
# env:   RESTRICT=FILE RDEPTH=d  add restriction counting constraints (maj_cnf.py --restrict)
#        HMIN=h                  start at h (earlier refutations taken from another cert)
set -euo pipefail
n="$1"; k="$2"; out="$3"; budget="${4:-86400}"
here="$(cd "$(dirname "$0")" && pwd)"
CADICAL="${CADICAL:-/tmp/cadical/build/cadical}"
LRATCHECK="${LRATCHECK:-/tmp/drat-trim/lrat-check}"
extra=()
[ -n "${RESTRICT:-}" ] && extra=(--restrict "$RESTRICT" --rdepth "${RDEPTH:-1}")
mkdir -p "$out"
cert="$out/THR${k}_${n}.cert"
echo "# THR_${k}^${n} exact monotone (AND/OR, fan-in 2) circuit size, research/medianet/exact/maj_cnf.py -k $k ${extra[*]:-}" > "$cert"
echo "# columns: h  status  solve_s  check_s  cnf_sha256  proof_sha256  lrat-check" >> "$cert"
for ((h = ${HMIN:-1}; ; h++)); do
  cnf="$out/thr${k}_${n}_g${h}.cnf"; prf="$out/thr${k}_${n}_g${h}.lrat"; map="$out/thr${k}_${n}_g${h}.json"
  python3 "$here/maj_cnf.py" "$n" "$h" -k "$k" "${extra[@]}" -o "$cnf" -m "$map" 2>/dev/null
  t0=$(date +%s.%N)
  set +e; timeout "$budget" "$CADICAL" -q --lrat=true --binary=false "$cnf" "$prf" > "$out/thr${k}_${n}_g${h}.log" 2>&1; rc=$?; set -e
  t1=$(date +%s.%N)
  if [ "$rc" -eq 10 ]; then
    python3 "$here/decode_circuit.py" "$map" "$out/thr${k}_${n}_g${h}.log" -o "$out/THR${k}_${n}.mm" > /dev/null
    printf '%s  SAT  %.2f  -  %s  -  circuit checked on all 2^%s inputs\n' "$h" "$(echo "$t1-$t0" | bc)" \
      "$(sha256sum "$cnf" | cut -c1-16)" "$n" | tee -a "$cert"
    echo "THR_${k}^${n}: exact size $h" | tee -a "$cert"
    grep -E '^(min|max|out) ' "$out/THR${k}_${n}.mm" | sed 's/^/# /' >> "$cert"
    rm -f "$prf"; exit 0
  fi
  if [ "$rc" -ne 20 ]; then
    echo "$h  OPEN(rc=$rc)  $(echo "$t1-$t0" | bc)" | tee -a "$cert"; rm -f "$prf"; exit 1
  fi
  chk=$("$LRATCHECK" "$cnf" "$prf" 2>&1 | grep -aoE "^c (VERIFIED|NOT VERIFIED)" | head -1 || true)
  t2=$(date +%s.%N)
  printf '%s  UNSAT  %.2f  %.2f  %s  %s  %s\n' "$h" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
    "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk" | tee -a "$cert"
  rm -f "$prf"
  [ "$chk" = "c VERIFIED" ] || { echo "proof check failed for h=$h" >&2; exit 1; }
done
