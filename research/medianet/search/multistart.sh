#!/bin/bash
# Multi-start search for a selection kernel: random tableau start -> short SAT window
# resynthesis, for each seed. Prints one summary line per seed; keep the lowest live count.
#   ./multistart.sh K FIRST_SEED LAST_SEED RESYNTH_SECONDS OUTDIR
set -euo pipefail
k=$1; first=$2; last=$3; secs=$4; out=$5
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
for seed in $(seq "$first" "$last"); do
  python3 "$here/tableau.py" "$k" 10 "$seed" "$out/start_$seed.mm" --random-start > /dev/null
  RESYNTH_BUDGET=20000 timeout $((secs + 120)) python3 "$here/resynth.py" \
    "$out/start_$seed.mm" "$out/rs_$seed.mm" "$secs" "$seed" 10 > "$out/rs_$seed.log" 2>&1 || true
  echo "seed $seed: $(head -1 "$out/rs_$seed.log") -> $(tail -1 "$out/rs_$seed.log")"
done
