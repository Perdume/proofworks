#!/usr/bin/env bash
# Exact monotone circuit size of THR_k^n (= min/max ops for the k-th largest of n values):
# refute "exactly h gates" for h = 1, 2, ... with kissat + DRAT (each proof checked by drat-trim)
# until an h is satisfiable; decode that circuit and check it on all 2^n inputs.
# Writes OUT/THR<k>_<n>.cert with hashes, timings and the circuit.
#
# usage: thr_exact.sh N K OUTDIR [SOLVER_TIMEOUT_S]
# env:   RESTRICT=FILE RDEPTH=d STRUCTURAL=1   restriction counting constraints
#                       (maj_cnf.py --restrict/--rdepth/--structural, LEMMAS.md L5)
#        CUBES="13 14"  refute these h by cube-and-conquer (cube_prove.py, CUBE_DEPTH, JOBS,
#                       CUBE_OPTS); the per-cube record goes to OUT/THR<k>_<n>_g<h>_*.cert, and a
#                       finished record already in OUT is reused
#        KISSAT_OPTS    extra options for the monolithic solver calls
#        HMAX=h         stop after refuting h (a lower bound h+1, no circuit)
set -euo pipefail
n="$1"; k="$2"; out="$3"; budget="${4:-86400}"
here="$(cd "$(dirname "$0")" && pwd)"
KISSAT="${KISSAT:-/tmp/kissat/build/kissat}"
DRATTRIM="${DRATTRIM:-/tmp/drat-trim/drat-trim}"
extra=(); cextra=()
if [ -n "${RESTRICT:-}" ]; then
  extra=(--restrict "$RESTRICT" --rdepth "${RDEPTH:-1}")
  [ -n "${STRUCTURAL:-}" ] && extra+=(--structural)
fi
mkdir -p "$out"
cert="$out/THR${k}_${n}.cert"
echo "# THR_${k}^${n} exact monotone (AND/OR, fan-in 2) circuit size: maj_cnf.py -k $k ${extra[*]:-}" > "$cert"
[ -n "${RESTRICT:-}" ] && echo "# restriction table $(basename "$RESTRICT") sha256 $(sha256sum "$RESTRICT" | cut -c1-16)" >> "$cert"
echo "# columns: h  status  solve_s  check_s  cnf_sha256  proof_sha256  drat-trim" >> "$cert"
for ((h = 1; h <= ${HMAX:-999}; h++)); do
  if [[ " ${CUBES:-} " == *" $h "* ]]; then
    prev=$(ls "$out"/THR${k}_${n}_g${h}_*d${CUBE_DEPTH:-3}.cert 2>/dev/null | head -1 || true)
    if [ -n "$prev" ] && tail -n 1 "$prev" | grep -q "gates refuted"; then
      rc=0                                   # reuse a finished cube run in OUT
    else
      set +e
      python3 "$here/cube_prove.py" "$n" "$h" -k "$k" "$out" "${extra[@]}" --depth "${CUBE_DEPTH:-3}" \
        -j "${JOBS:-$(nproc)}" ${CUBE_OPTS:-} > "$out/thr${k}_${n}_g${h}_cubes.log" 2>&1; rc=$?
      set -e
    fi
    c=$(ls "$out"/THR${k}_${n}_g${h}_*d${CUBE_DEPTH:-3}.cert | head -1)
    tot=$(awk '/^# total solve/{print $4}' "$c")
    base=$(awk '/^# base_cnf_sha256/{print $3}' "$c")
    if [ "$rc" -ne 0 ]; then echo "$h  OPEN(cubes)  $tot  see $(basename "$c")" | tee -a "$cert"; exit 1; fi
    printf '%s  UNSAT  %s  -  %s  cubes  VERIFIED %s\n' "$h" "$tot" "$base" "$(basename "$c")" | tee -a "$cert"
    continue
  fi
  cnf="$out/thr${k}_${n}_g${h}.cnf"; prf="$out/thr${k}_${n}_g${h}.drat"; map="$out/thr${k}_${n}_g${h}.json"
  python3 "$here/maj_cnf.py" "$n" "$h" -k "$k" "${extra[@]}" -o "$cnf" -m "$map" 2>/dev/null
  t0=$(date +%s.%N)
  set +e; timeout "$budget" "$KISSAT" -q ${KISSAT_OPTS:-} "$cnf" "$prf" > "$out/thr${k}_${n}_g${h}.log" 2>&1; rc=$?; set -e
  t1=$(date +%s.%N)
  if [ "$rc" -eq 10 ]; then
    python3 "$here/decode_circuit.py" "$map" "$out/thr${k}_${n}_g${h}.log" -o "$out/THR${k}_${n}.mm" > /dev/null
    printf '%s  SAT  %.2f  -  %s  -  circuit checked on all 2^%s inputs\n' "$h" "$(echo "$t1-$t0" | bc)" \
      "$(sha256sum "$cnf" | cut -c1-16)" "$n" | tee -a "$cert"
    echo "THR_${k}^${n}: exact size $h" | tee -a "$cert"
    grep -E '^(min|max|out) ' "$out/THR${k}_${n}.mm" | sed 's/^/# /' >> "$cert"
    rm -f "$prf" "$cnf"; exit 0
  fi
  if [ "$rc" -ne 20 ]; then
    echo "$h  OPEN(rc=$rc)  $(echo "$t1-$t0" | bc)" | tee -a "$cert"; rm -f "$prf"; exit 1
  fi
  chk=$("$DRATTRIM" "$cnf" "$prf" -t 200000 2>&1 | tr "\r" "\n" | grep -aoE "^s (VERIFIED|NOT VERIFIED)" | head -1 || true)
  t2=$(date +%s.%N)
  printf '%s  UNSAT  %.2f  %.2f  %s  %s  %s\n' "$h" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
    "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk" | tee -a "$cert"
  rm -f "$prf" "$cnf" "$map" "$out/thr${k}_${n}_g${h}.log"
  [ "$chk" = "s VERIFIED" ] || { echo "proof check failed for h=$h" >&2; exit 1; }
done
echo "THR_${k}^${n}: lower bound $((HMAX + 1)) (h = 1..$HMAX refuted)" | tee -a "$cert"
