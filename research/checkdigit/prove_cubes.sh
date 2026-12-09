#!/usr/bin/env bash
# prove_cubes.sh q OUTDIR [CLASSES] [SOLVER_TIMEOUT_S]
# Refutes "a length-4 code over q symbols with one check symbol detects all single errors plus CLASSES"
# (default T,W = adjacent transpositions and twin errors everywhere; T@i/W@i limits a class to one adjacent pair,
# and the cubes need T and W at pair 2 = positions 3-4): builds the CNF (cd_cnf.py), splits it into the symmetry cubes (mkcubes.py,
# whose cover lemma is re-checked by brute force), refutes every cube with kissat + DRAT, checks each proof
# with drat-trim and writes OUTDIR/Q<q>_L4_TW.cert.  Proofs are deleted after checking (they can be large).
set -euo pipefail
q=$1; out=$2; classes=${3:-T,W}; tmo=${4:-36000}
case ",$classes," in *,T,*|*,T@2,*) ;; *) echo "cubes need T at positions 3-4" >&2; exit 2;; esac
case ",$classes," in *,W,*|*,W@2,*) ;; *) echo "cubes need W at positions 3-4" >&2; exit 2;; esac
tag=$(echo "$classes" | tr ',@' '_a')
here=$(cd "$(dirname "$0")" && pwd)
KISSAT=${KISSAT:-/tmp/kissat/build/kissat}; DRATTRIM=${DRATTRIM:-/tmp/drat-trim/drat-trim}
mkdir -p "$out/cubes"
python3 "$here/cd_cnf.py" "$q" 4 "$classes" "$out/base.cnf" >&2
python3 "$here/mkcubes.py" --check-cover "$q" >&2
python3 "$here/mkcubes.py" "$out/base.cnf" "$out/cubes" "$q" >/dev/null
cert="$out/Q${q}_L4_${tag}.cert"
{
  echo "# q=$q length 4, classes single+$classes: every symmetry cube refuted (research/checkdigit/prove_cubes.sh $q OUT $classes)"
  echo "# base_cnf_sha256 $(sha256sum "$out/base.cnf" | cut -c1-16)"
  echo "# columns: cube  status  solve_s  check_s  cnf_sha256  proof_sha256  drat-trim"
} > "$cert"
all=1
for c in "$out"/cubes/*.cnf; do
  n=$(basename "$c" .cnf); p="$out/$n.drat"
  s=$(date +%s.%N); set +e; timeout "$tmo" "$KISSAT" -q --no-binary "$c" "$p" >/dev/null; rc=$?; set -e
  t1=$(python3 -c "import time;print(f'{time.time()-$s:.2f}')")
  if [ $rc -ne 20 ]; then echo "$n  rc=$rc  $t1  -  -  -  -" >> "$cert"; all=0; rm -f "$p"; continue; fi
  s=$(date +%s.%N); v=$("$DRATTRIM" "$c" "$p" -t 100000 | grep -aoE 's (VERIFIED|NOT VERIFIED)' | head -1 || true)
  t2=$(python3 -c "import time;print(f'{time.time()-$s:.2f}')")
  echo "$n  UNSAT  $t1  $t2  $(sha256sum "$c" | cut -c1-16)  $(sha256sum "$p" | cut -c1-16)  $v" >> "$cert"
  [ "$v" = "s VERIFIED" ] || all=0
  rm -f "$p"
done
if [ $all = 1 ]; then echo "Q$q: every cube refuted and verified" | tee -a "$cert"; else echo "Q$q: NOT all cubes refuted" | tee -a "$cert"; exit 1; fi
