#!/usr/bin/env bash
# Second proof of M(5) >= 18 (OP-14), independent of msearch3: cube-and-conquer on split_cnf.py 5 15, "15 gates
# compute THR_2, THR_3, THR_4 of five inputs and their signals give THR_1 with one OR and THR_5 with one AND".
#   1. table: the DRAT-certified rows of fsearch/TABLE.txt, as in prove_sort5_lb17.sh;
#   2. base = split_cnf.py 5 15 TABLE --rdepth 2 (54,928 variables, 187,676 clauses);
#   3. leaves = split_cubes.py: 399 cubes on the operands and types of the second and third gate;
#   4. every leaf, and the cover formula (base + the negation of every leaf), is refuted by CaDiCaL 3.1.0 with
#      an LRAT proof streamed into lrat-check (run_cubes_stream.sh): first with T1 seconds per leaf, then the
#      leaves that took longer with no limit;
#   5. check_split.py --assemble writes OUTDIR/SORT5_split.cert; check_split.py checks it.
# usage: prove_sort5_split.sh OUTDIR [JOBS] [T1]          ($CADICAL, $LRAT_CHECK as in run_cubes_stream.sh)
# SPLIT_T2=S caps pass 2 at S seconds per leaf (default none): SPLIT_T2=1 is a few-minute run of the whole
# pipeline that ends with the 142 hard leaves listed as open.
# The 2026-12-18/19 run (2.1-2.3 GHz Xeon vCPUs): 257 leaves took 0.1 s each, the other 142 from 43 s to 4.1 h
# (median 29 min); 100.7 solver hours and 829 GB of LRAT in all, none of it stored (certs/SORT5_split.cert).
set -euo pipefail
out="$1"; jobs="${2:-$(nproc)}"; t1="${3:-10}"
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out/p1" "$out/p2" "$out/cover"
grep -v -E '^5 (10|14|15|30) ' "$here/fsearch/TABLE.txt" | grep -v '^#' > "$out/table.txt"
echo "5 10 13   # ranks 2,4: DRAT-certified part only (h <= 12 refuted)" >> "$out/table.txt"
echo "5 14 15   # ranks 2,3,4: prove_sort5_lb17.sh" >> "$out/table.txt"
python3 "$here/split_cnf.py" 5 15 "$out/table.txt" "$out/p1/base.cnf" --rdepth 2 --map "$out/base.map"
python3 "$here/split_cubes.py" "$out/base.map" > "$out/p1/cubes.txt"
n=$(wc -l < "$out/p1/cubes.txt")
run() {  # DIR TIMEOUT: one leaf per job
  local m; m=$(wc -l < "$1/cubes.txt")
  [ "$m" -gt 0 ] || return 0
  seq 0 $((m - 1)) | xargs -P "$jobs" -I{} bash "$here/run_cubes_stream.sh" "$1" "$2" {} {}
}
run "$out/p1" "$t1"
awk -F'\t' '$3 != "UNSATISFIABLE" {print $2}' "$out/p1/results.tsv" | cut -d' ' -f1 | sort -n > "$out/p2/ids.txt"
awk 'FILENAME == ARGV[1] {d[$1] = 1; next} ($1 in d)' "$out/p2/ids.txt" "$out/p1/cubes.txt" > "$out/p2/cubes.txt"
ln -sf ../p1/base.cnf "$out/p2/base.cnf"
echo "pass 1: $(grep -c UNSATISFIABLE "$out/p1/results.tsv") of $n leaves refuted in $t1 s; pass 2: $(wc -l < "$out/p2/cubes.txt")"
run "$out/p2" "${SPLIT_T2:-864000}"
{ grep -m1 '^p cnf' "$out/p1/base.cnf" | awk -v k="$n" '{print "p cnf", $3, $4 + k}'
  grep -v '^[cp]' "$out/p1/base.cnf"
  cut -d'|' -f2 "$out/p1/cubes.txt" | awk '{s = ""; for (i = 1; i <= NF; i++) s = s (-$i) " "; print s "0"}'; } > "$out/cover/base.cnf"
echo "cover - | " > "$out/cover/cubes.txt"
run "$out/cover" 3600
python3 "$here/check_split.py" --assemble "$out/SORT5_split.cert" "$out/p1/results.tsv" "$out/p2/results.tsv" \
  "$out/cover/results.tsv"
python3 "$here/check_split.py" "$out/SORT5_split.cert"
