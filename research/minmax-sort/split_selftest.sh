#!/usr/bin/env bash
# Quick test of split_cnf.py (seconds): with the certified table of prove_sort5_split.sh the split formula must
# be UNSAT for n = 3, g = 3 and n = 4, g = 7, and SAT for n = 3, g = 4 and n = 4, g = 8 (M(3) = 6 = 4 + 2 and
# M(4) = 10 = 8 + 2), and every model must decode to a circuit that computes THR_2..THR_{n-1} and whose chosen
# signals give THR_1 by OR and THR_n by AND (checked on all rows). SPLIT_SLOW=1 adds n = 5, g = 16 (SAT: kissat
# found a model in about 2 minutes, CaDiCaL had none after 15). Solver: $SOLVER, default $CADICAL, default
# /tmp/cadical/build/cadical (any solver that prints "s" and "v" lines and exits with 10 or 20).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cad="${SOLVER:-${CADICAL:-/tmp/cadical/build/cadical}}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
grep -v -E '^5 (10|14|15|30) ' "$here/fsearch/TABLE.txt" | grep -v '^#' > "$tmp/table.txt"
echo "5 10 13" >> "$tmp/table.txt"; echo "5 14 15" >> "$tmp/table.txt"
cases="3:3:20 3:4:10 4:7:20 4:8:10"
[ "${SPLIT_SLOW:-0}" = 1 ] && cases="$cases 5:16:10"
fail=0
for c in $cases; do
  IFS=: read -r n g want <<< "$c"
  python3 "$here/split_cnf.py" "$n" "$g" "$tmp/table.txt" "$tmp/s.cnf" --map "$tmp/s.map" 2>/dev/null
  set +e; "$cad" -q "$tmp/s.cnf" > "$tmp/s.out"; rc=$?; set -e
  msg="n=$n g=$g: $(grep -m1 '^s ' "$tmp/s.out" | cut -c3-)"
  if [ "$rc" != "$want" ]; then msg="$msg, expected exit $want"; fail=1
  elif [ "$rc" = 10 ]; then msg="$msg, $(python3 "$here/split_cnf.py" --decode "$tmp/s.map" "$tmp/s.out" | tail -n 1)"
    python3 "$here/split_cnf.py" --decode "$tmp/s.map" "$tmp/s.out" > /dev/null || fail=1; fi
  echo "$msg"
done
[ "$fail" = 0 ] && echo "split_selftest: OK" || { echo "split_selftest: FAILED"; exit 1; }
