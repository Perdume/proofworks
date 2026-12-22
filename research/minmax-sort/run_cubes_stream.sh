#!/usr/bin/env bash
# Cube-and-conquer worker with streamed LRAT checking (no proof file on disk). Like
# research/locarr/run_cubes.sh: DIR holds base.cnf and cubes.txt ("<id> <name...> | <unit literals>"),
# cubes are claimed one at a time (mkdir DIR/claim/<line>), and each gets one line in DIR/results.tsv:
#   line  name  result  solve-secs  proof-bytes  proof-sha256  check  check-secs  cnf-sha256
# Difference: CaDiCaL writes its LRAT proof into a FIFO; tee passes it to lrat-check (reading a second
# FIFO while the solver runs) and to wc/sha256sum, so a proof of any length needs no disk. lrat-check
# reads the proof front to back, so the check is the same as on a file (same sha256 as a file run).
#   run_cubes_stream.sh DIR [TIMEOUT_PER_CUBE_SECS] [FIRST] [LAST]      (lines counted from 0)
# Tools: $CADICAL (default /tmp/cadical/build/cadical), $LRAT_CHECK (default /tmp/drat-trim/lrat-check).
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
  name=$(echo "$line" | cut -d'|' -f1 | sed 's/ *$//')
  units=$(echo "$line" | cut -d'|' -f2)
  nu=$(echo $units | wc -w)
  cnf="$scratch/cube.cnf"
  { echo "p cnf $nv $((nc + nu))"; cat "$scratch/body"; for u in $units; do echo "$u 0"; done; } > "$cnf"
  csha=$(sha256sum "$cnf" | cut -c1-64)
  rm -f "$scratch/p1" "$scratch/p2" "$scratch/p3" "$scratch/chk" "$scratch/sha" "$scratch/bytes" "$scratch/chk.done"
  mkfifo "$scratch/p1" "$scratch/p2" "$scratch/p3"
  ( s2=$(date +%s.%N); "$lrat" "$cnf" "$scratch/p2" > "$scratch/chk" 2>&1; e2=$(date +%s.%N)
    printf '%.1f\n' "$(echo "$e2 - $s2" | bc)" > "$scratch/chk.done" ) &
  ckpid=$!
  ( sha256sum < "$scratch/p3" | cut -c1-64 > "$scratch/sha" ) &
  shpid=$!
  ( tee "$scratch/p2" < "$scratch/p1" | tee "$scratch/p3" | wc -c > "$scratch/bytes" ) &
  tpid=$!
  s=$(date +%s.%N)
  timeout "$tmo" "$cadical" -q --lrat --no-binary "$cnf" "$scratch/p1" > "$scratch/cube.out"
  e=$(date +%s.%N)
  # if the solver died before opening its proof file, the readers still wait for a writer on p1: opening it
  # read-write never blocks and, closed at once, gives them end of file
  exec 3<>"$scratch/p1"; exec 3>&-
  wait "$tpid"; wait "$shpid"; wait "$ckpid"
  res=$(grep '^s ' "$scratch/cube.out" | cut -c3-); res=${res:-TIMEOUT}
  st=$(printf '%.1f' "$(echo "$e - $s" | bc)")
  bytes=0; sha=-; chk=-; ct=0
  if [ "$res" = UNSATISFIABLE ]; then
    bytes=$(cat "$scratch/bytes"); sha=$(cat "$scratch/sha")
    if tr -d '\r' < "$scratch/chk" | grep -qx 'c VERIFIED'; then chk=VERIFIED; else chk=NOT-VERIFIED; fi
    ct=$(cat "$scratch/chk.done")
  elif [ "$res" = SATISFIABLE ]; then
    cp "$scratch/cube.out" "$dir/SAT_cube_$i.out"
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$i" "$name" "$res" "$st" "$bytes" "$sha" "$chk" "$ct" "$csha" >> "$dir/results.tsv"
done
rm -rf "$scratch"
