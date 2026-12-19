#!/usr/bin/env bash
# Quick gate for research/minmax-sort/fsearch (about a minute on 4 vCPU):
#   1. build msearch3, rebuild the exact table for m <= 4 and the n = 5 single ranks from nothing,
#      and compare with TABLE.txt;
#   2. re-check every stored circuit (circuits/*.txt) with the independent checker;
#   3. sort5: with the whole table (it holds M_5({2,3,4}) >= 15 and M_5({1,2,3,4}) >= 16) 16 ops are refuted
#      at the root; with the first 42 lines (the table before those rows) the direct search refutes 16 ops on
#      a sample of the 442 prefixes. The full direct run is
#      `head -n 42 TABLE.txt > t42.txt && msearch3 5 16 -t t42.txt -D 4` (about 30 min on 2 threads);
#   4. sort5 17: the committed logs logs/sort5_N17_*.log together refute all 442 prefix orbits. Blocks of the
#      one-job-per-prefix log can be re-run with rerun_prefixes.py (prefix 179 takes about 4 min).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
g++ -O3 -march=native -std=c++17 -pthread -o "$tmp/msearch3" "$here/msearch3.cpp"
python3 "$here/build_table.py" "$tmp/msearch3" "$tmp/table.txt" --max-m 4 > "$tmp/build.log"
python3 "$here/build_table.py" "$tmp/msearch3" "$tmp/table.txt" --min-m 5 --max-m 5 --only 5:1 --only 5:2 --only 5:3 >> "$tmp/build.log"
fail=0
while read -r m mask val _; do
  want=$(awk -v m="$m" -v k="$mask" '$1==m && $2==k {print $3; exit}' "$here/TABLE.txt")
  if [ "$want" != "$val" ]; then echo "MISMATCH m=$m mask=$mask: rebuilt $val, TABLE.txt $want"; fail=1; fi
done < <(grep -v '^#' "$tmp/table.txt")
echo "table rebuilt: $(grep -vc '^#' "$tmp/table.txt") entries agree with TABLE.txt"
for f in "$here"/circuits/*.txt; do
  b=$(basename "$f" .txt)            # n<n>_<ranks>_g<gates>
  n=${b#n}; n=${n%%_*}; ranks=$(echo "$b" | cut -d_ -f2)
  python3 "$here/check_circuit.py" "$n" "$ranks" "$f" | tail -1
done
head -n 42 "$here/TABLE.txt" > "$tmp/t42.txt"
r16=$("$tmp/msearch3" 5 16 -t "$here/TABLE.txt" -D 4 -j 2 2>/dev/null || true)
r16d=$("$tmp/msearch3" 5 16 -t "$tmp/t42.txt" -D 4 -j 2 -P 0:30 2>/dev/null || true)
echo "sort5 16, whole table: $r16"; echo "sort5 16, direct search, prefixes 0..30: $r16d"
[ "$r16" = "NONE <= 16" ] || { echo "sort5 16 not refuted"; fail=1; }
[ "$r16d" = "NONE <= 16 in prefixes [0, 30) of 442" ] || { echo "sort5 16 sample not refuted"; fail=1; }
cov=$(python3 "$here/done_ranges.py" "$here"/logs/sort5_N17_*.log | head -n 1)
echo "sort5 17, committed logs: $cov"
case "$cov" in "refuted 442 of 442 prefixes"*) ;; *) echo "sort5 17 logs do not cover all prefixes"; fail=1;; esac
[ "$fail" = 0 ] && echo "fsearch verify: OK"
