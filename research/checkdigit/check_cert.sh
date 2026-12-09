#!/usr/bin/env bash
# check_cert.sh: re-derive the q = 6 impossibility certificate (certs/Q6_L4_T_W.cert, a few seconds) when
# kissat and drat-trim are available (KISSAT/DRATTRIM, PATH, or /tmp from research/medianet/tools/build_solvers.sh);
# compare the CNF hashes and verdicts with the committed certificate. Otherwise print SKIPPED.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
K=${KISSAT:-$(command -v kissat || echo /tmp/kissat/build/kissat)}
D=${DRATTRIM:-$(command -v drat-trim || echo /tmp/drat-trim/drat-trim)}
if [ ! -x "$K" ] || [ ! -x "$D" ]; then
  echo "cert: SKIPPED (kissat/drat-trim not built; research/medianet/tools/build_solvers.sh); committed: $(grep -c UNSAT "$here/certs/Q6_L4_T_W.cert") cubes refuted"
  exit 0
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
KISSAT=$K DRATTRIM=$D "$here/prove_cubes.sh" 6 "$tmp" T,W 600 > "$tmp/log" 2>&1 || { cat "$tmp/log"; exit 1; }
cert=$(ls "$tmp"/Q6_L4_*.cert)
strip() { awk '!/^#/ && NF >= 7 {print $1, $2, $5, $7, $8}' "$1"; }
diff <(strip "$cert") <(strip "$here/certs/Q6_L4_T_W.cert") > /dev/null \
  || { echo "cert: re-derived certificate differs"; diff <(strip "$cert") <(strip "$here/certs/Q6_L4_T_W.cert"); exit 1; }
grep -q "base_cnf_sha256 $(grep -o 'base_cnf_sha256 [0-9a-f]*' "$here/certs/Q6_L4_T_W.cert" | cut -d' ' -f2)" "$cert" \
  || { echo "cert: base CNF hash differs"; exit 1; }
echo "cert: q=6 length-4 T+W impossibility re-derived: $(grep -c 'VERIFIED' "$cert") cubes refuted, DRAT proofs checked by drat-trim, hashes equal"
# q = 6, length 3, all five classes: one instance, refuted directly
python3 "$here/sym_cnf.py" 6 3 T,W,JT,JW none "$tmp/l3.cnf" > /dev/null
want=$(awk '$1 == "q6_L3_all" {print $3}' "$here/certs/Q6_L3_all.cert")
[ "$(sha256sum "$tmp/l3.cnf" | cut -c1-16)" = "$want" ] || { echo "cert: q6_L3_all CNF hash differs"; exit 1; }
set +e; "$K" -q --no-binary "$tmp/l3.cnf" "$tmp/l3.drat" > /dev/null; rc=$?; set -e
[ $rc = 20 ] || { echo "cert: q6_L3_all not refuted (kissat rc=$rc)"; exit 1; }
v=$("$D" "$tmp/l3.cnf" "$tmp/l3.drat" || true)
grep -aq 's VERIFIED' <<< "$v" || { echo "cert: q6_L3_all DRAT proof not verified"; exit 1; }
echo "cert: q=6 length-3 all-five-classes impossibility re-derived (DRAT checked by drat-trim, CNF hash equal)"
