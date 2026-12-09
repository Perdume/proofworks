#!/usr/bin/env bash
# Worker for cube-and-conquer (research/locarr/cubes.py output in DIR). Claims cubes one at
# a time (mkdir lock), writes base.cnf + the cube's unit clauses to a scratch CNF, solves it
# with CaDiCaL writing an LRAT proof, checks the proof with lrat-check (drat-trim repository),
# deletes both, and appends one line to DIR/results.tsv:
#   index  cube-columns  result  solve-secs  proof-bytes  proof-sha256  check  check-secs  cnf-sha256
#   run_cubes.sh DIR [TIMEOUT_PER_CUBE_SECS] [FIRST] [LAST]
# Tools: $CADICAL (default /tmp/cadical/build/cadical), $LRAT_CHECK (default
# /tmp/drat-trim/lrat-check); research/medianet/tools/build_solvers.sh builds both.
set -u
dir="$1"; tmo="${2:-14400}"
cadical="${CADICAL:-/tmp/cadical/build/cadical}"; lrat="${LRAT_CHECK:-/tmp/drat-trim/lrat-check}"
scratch="${SCRATCH:-/tmp}/cube-$$"
mkdir -p "$dir/claim" "$scratch"
n=$(wc -l < "$dir/cubes.txt")
first="${3:-0}"; last="${4:-$((n - 1))}"
nv=$(grep '^p cnf' "$dir/base.cnf" | awk '{print $3}'); nc=$(grep '^p cnf' "$dir/base.cnf" | awk '{print $4}')
grep -v '^[cp]' "$dir/base.cnf" > "$scratch/body"
for i in $(seq "$first" "$last"); do
  mkdir "$dir/claim/$i" 2>/dev/null || continue
  line=$(sed -n "$((i + 1))p" "$dir/cubes.txt")
  cols=$(echo "$line" | cut -d'|' -f1 | cut -d' ' -f2- | sed 's/ *$//')
  units=$(echo "$line" | cut -d'|' -f2)
  nu=$(echo $units | wc -w)
  cnf="$scratch/cube.cnf"
  { echo "p cnf $nv $((nc + nu))"; cat "$scratch/body"; for u in $units; do echo "$u 0"; done; } > "$cnf"
  csha=$(sha256sum "$cnf" | cut -c1-64)
  s=$(date +%s.%N)
  timeout "$tmo" "$cadical" -q --lrat --no-binary "$cnf" "$scratch/cube.lrat" > "$scratch/cube.out"
  e=$(date +%s.%N)
  res=$(grep '^s ' "$scratch/cube.out" | cut -c3-); res=${res:-TIMEOUT}
  st=$(printf '%.1f' "$(echo "$e - $s" | bc)")
  bytes=0; sha=-; chk=-; ct=0
  if [ "$res" = UNSATISFIABLE ]; then
    bytes=$(stat -c %s "$scratch/cube.lrat"); sha=$(sha256sum "$scratch/cube.lrat" | cut -c1-64)
    s2=$(date +%s.%N)
    if "$lrat" "$cnf" "$scratch/cube.lrat" 2>&1 | tr -d '\r' | grep -qx 'c VERIFIED'; then chk=VERIFIED; else chk=NOT-VERIFIED; fi
    e2=$(date +%s.%N)
    ct=$(printf '%.1f' "$(echo "$e2 - $s2" | bc)")
  elif [ "$res" = SATISFIABLE ]; then
    cp "$scratch/cube.out" "$dir/SAT_cube_$i.out"
  fi
  rm -f "$scratch/cube.lrat"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$i" "$cols" "$res" "$st" "$bytes" "$sha" "$chk" "$ct" "$csha" >> "$dir/results.tsv"
done
rm -rf "$scratch"
