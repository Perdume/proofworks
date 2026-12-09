#!/usr/bin/env bash
# Prove "MAJ_n needs at least G AND/OR gates" (= the median of n needs at least G min/max
# operations): refute "exactly h gates" for every h < G with DRAT proofs, check each proof
# with drat-trim, and record CNF/proof hashes in a certificate file.
#
# usage: prove_lower_bound.sh N G OUTDIR [SOLVER_TIMEOUT_S]
# env:   RESTRICT=FILE RDEPTH=d  restriction counting constraints (maj_cnf.py --restrict,
#                                LEMMAS.md L5; FILE must hold proven THR lower bounds only)
#        KISSAT_OPTS="--unsat"   extra solver options;  HLOW=h  stop after refuting h
# needs: kissat and drat-trim (tools/build_solvers.sh), python3
#
# Other admissible sets / outputs (OP-02): ENC_ARGS is passed to maj_cnf.py (for example
# "--heights 2,2,3"), CERT names the certificate file and TITLE its first line.
set -euo pipefail
n="$1"; G="$2"; out="$3"; budget="${4:-86400}"
here="$(cd "$(dirname "$0")" && pwd)"
KISSAT="${KISSAT:-/tmp/kissat/build/kissat}"
DRATTRIM="${DRATTRIM:-/tmp/drat-trim/drat-trim}"
ENC_ARGS="${ENC_ARGS:-}"
CERT="${CERT:-MAJ${n}_lb${G}}"
TITLE="${TITLE:-MAJ_$n lower bound $G}"
extra=()
[ -n "${RESTRICT:-}" ] && extra=(--restrict "$RESTRICT" --rdepth "${RDEPTH:-1}")
[ -n "${RESTRICT:-}" ] && [ -n "${STRUCTURAL:-}" ] && extra+=(--structural)
mkdir -p "$out"
cert="$out/$CERT.cert"
echo "# $TITLE: every h < $G refuted (exact synthesis, research/medianet/exact/maj_cnf.py${ENC_ARGS:+ $ENC_ARGS})" > "$cert"
if [ -n "${RESTRICT:-}" ]; then
  echo "# maj_cnf.py options: ${extra[*]}; restriction table sha256 $(sha256sum "$RESTRICT" | cut -c1-16); kissat ${KISSAT_OPTS:-}" >> "$cert"
fi
echo "# columns: h  status  solve_s  check_s  cnf_sha256  proof_sha256  drat-trim" >> "$cert"
for ((h = G - 1; h >= ${HLOW:-1}; h--)); do
  cnf="$out/maj${n}_g${h}.cnf"; prf="$out/maj${n}_g${h}.drat"
  # shellcheck disable=SC2086
  python3 "$here/maj_cnf.py" "$n" "$h" $ENC_ARGS "${extra[@]}" -o "$cnf" 2>/dev/null
  t0=$(date +%s.%N)
  set +e; timeout "$budget" "$KISSAT" -q ${KISSAT_OPTS:-} "$cnf" "$prf" > "$out/maj${n}_g${h}.log" 2>&1; rc=$?; set -e
  t1=$(date +%s.%N)
  if [ "$rc" -ne 20 ]; then
    echo "h=$h: solver exit $rc (10 = SAT, 20 = UNSAT, 124 = timeout)" >&2
    echo "$h  NOT-REFUTED(rc=$rc)" >> "$cert"; exit 1
  fi
  chk=$("$DRATTRIM" "$cnf" "$prf" -t 200000 2>&1 | tr "\r" "\n" | grep -aoE "^s (VERIFIED|NOT VERIFIED)" | head -1 || true)
  t2=$(date +%s.%N)
  printf '%s  UNSAT  %.2f  %.2f  %s  %s  %s\n' "$h" "$(echo "$t1-$t0" | bc)" "$(echo "$t2-$t1" | bc)" \
    "$(sha256sum "$cnf" | cut -c1-16)" "$(sha256sum "$prf" | cut -c1-16)" "$chk" | tee -a "$cert"
  [ -n "${KEEP_PROOFS:-}" ] || rm -f "$prf"
  [ "$chk" = "s VERIFIED" ] || { echo "proof check failed for h=$h" >&2; exit 1; }
done
if [ "${HLOW:-1}" -le 1 ]; then echo "${TITLE%% lower bound*}: all h < $G refuted and verified" | tee -a "$cert"; fi
