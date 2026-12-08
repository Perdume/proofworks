#!/usr/bin/env bash
# Re-runs every Track D micro-PoC and writes logs next to the probes. Needs g++, python3, `pip install allpairspy`.
set -euo pipefail; cd "$(dirname "$0")"; B=$(mktemp -d)
g++ -O3 -march=native -o "$B/ca_sa"   covering-arrays/probe_ca_sa.cpp
g++ -O3 -march=native -o "$B/ca_tabu" covering-arrays/probe_ca_tabu.cpp
g++ -O3 -march=native -o "$B/flip"    flipgraph-matmul/probe_flip.cpp
nproc; lscpu | grep -m1 'Model name' || true
{ echo "# SA, 60 s per instance, seed 5, 4 in parallel"
  export T0=1.5 COOL=0.9995
  for a in "15 2 13 3" "16 2 20 3" "17 3 16 2" "18 3 20 2"; do "$B/ca_sa" $a 60 5 & done; wait
  for a in "60 3 12 3" "20 2 50 3" "20 3 20 2" "32 4 13 2"; do "$B/ca_sa" $a 60 5 & done; wait
  echo "# Nurmela-style tabu, 40 s per instance, seed 7 (comparison)"
  for a in "15 2 13 3" "16 2 20 3" "18 3 20 2" "60 3 12 3"; do "$B/ca_tabu" $a 40 7 & done; wait
} 2>&1 | tee covering-arrays/probe_ca.log
python3 covering-arrays/probe_baseline_greedy.py 2>&1 | tee covering-arrays/probe_baseline_greedy.log
{ for a in "3 20 200000 1" "4 60 2000000 1" "4 60 2000000 2" "5 60 2000000 1"; do "$B/flip" $a > "$B/f.$a.log" & done; wait
  for a in "3 20 200000 1" "4 60 2000000 1" "4 60 2000000 2" "5 60 2000000 1"; do echo "## ./flip $a"; cat "$B/f.$a.log"; done
} 2>&1 | tee flipgraph-matmul/probe_flip.log
python3 addchain/probe_addchain.py 10 2>&1 | tee addchain/probe_addchain.log
