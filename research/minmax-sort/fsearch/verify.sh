#!/usr/bin/env bash
# Quick gate for research/minmax-sort/fsearch (about a minute on 4 vCPU):
#   1. build msearch3, rebuild the exact table for m <= 4 and the n = 5 single ranks from nothing,
#      and compare with TABLE.txt;
#   2. re-check every stored circuit (circuits/*.txt) with the independent checker;
#   3. sort5 with the stored table: 15 ops refuted at the root, 16 ops refuted on the first 22 of the 442
#      prefixes (the full 16-op refutation is `msearch3 5 16 -t TABLE.txt -D 4`, about 30 min on 2 threads).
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
r15=$("$tmp/msearch3" 5 15 -t "$here/TABLE.txt" -D 4 -j 2 2>/dev/null || true)
r16=$("$tmp/msearch3" 5 16 -t "$here/TABLE.txt" -D 4 -j 2 -P 0:22 2>/dev/null || true)
echo "sort5 15: $r15"; echo "sort5 16 (prefixes 0..22): $r16"
[ "$r15" = "NONE <= 15" ] || { echo "sort5 15 not refuted"; fail=1; }
[ "$r16" = "NONE <= 16 in prefixes [0, 22) of 442" ] || { echo "sort5 16 sample not refuted"; fail=1; }
[ "$fail" = 0 ] && echo "fsearch verify: OK"
