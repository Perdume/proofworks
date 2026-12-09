#!/usr/bin/env bash
# Resumable cube runner. Every line of JOBS is "BASE_CNF CUBE_FILE LINE".
# Solves BASE_CNF + the unit clauses of that cube line with kissat, appends
# "<cnf> <line> <status> <seconds>" to LOG, skips jobs already in LOG.
#
#   run_cubes.sh JOBS LOG WORKERS TIMEOUT [PROOF_DIR]
# With PROOF_DIR, kissat writes a DRAT proof and drat-trim checks it; the
# status becomes UNSAT-DRAT-OK only when drat-trim says "s VERIFIED", and the
# proof is deleted after the check (its sha256 goes to the log).
set -u
JOBS=$1 LOG=$2 W=$3 TO=$4 PROOF=${5:-}
KISSAT=${KISSAT:-/tmp/kissat/build/kissat}
DRATTRIM=${DRATTRIM:-/tmp/drat-trim/drat-trim}
touch "$LOG"
one() {
  cnf=$1 cubes=$2 i=$3
  key="$cnf $i "
  grep -qF "$key" "$LOG" && return 0
  tmp=$(mktemp /tmp/cube.XXXXXX.cnf)
  lits=$(sed -n "${i}p" "$cubes")
  read -r _ _ nv nc < <(head -1 "$cnf")
  k=$(echo $lits | wc -w)
  { echo "p cnf $nv $((nc + k))"; tail -n +2 "$cnf"; for l in $lits; do echo "$l 0"; done; } > "$tmp"
  s=$(date +%s.%N)
  if [ -n "$PROOF" ]; then
    timeout "$TO" "$KISSAT" -q -n "$tmp" "$PROOF/$$.$i.drat" > /dev/null 2>&1; rc=$?
  else
    timeout "$TO" "$KISSAT" -q -n "$tmp" > /dev/null 2>&1; rc=$?
  fi
  t=$(echo "$(date +%s.%N) - $s" | bc)
  case $rc in 10) st=SAT;; 20) st=UNSAT;; 124) st=TIMEOUT;; *) st=ERR$rc;; esac
  extra=""
  if [ -n "$PROOF" ] && [ "$st" = UNSAT ]; then
    h=$(sha256sum "$PROOF/$$.$i.drat" | cut -c1-16)
    "$DRATTRIM" "$tmp" "$PROOF/$$.$i.drat" -t 20000 > "$PROOF/$$.$i.chk" 2>&1
    if tr "\r" "\n" < "$PROOF/$$.$i.chk" | grep -q "^s VERIFIED"; then st=UNSAT-DRAT-OK; rm -f "$PROOF/$$.$i.chk"; else st=UNSAT-DRAT-FAIL; fi
    extra=" drat=$h check=$(echo "$(date +%s.%N) - $s - $t" | bc)"
  fi
  rm -f "$tmp" "$PROOF/$$.$i.drat"
  echo "$cnf $i $st $t$extra" >> "$LOG"
}
export -f one; export LOG TO PROOF KISSAT DRATTRIM
xargs -P "$W" -L 1 bash -c 'one "$@"' _ < "$JOBS"
