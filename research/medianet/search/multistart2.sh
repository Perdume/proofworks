#!/bin/bash
# Multi-start with resynth2.py: random tableau start -> resynth2 (ODC-weighted windows,
# plateau moves), one line per seed; keep the lowest live count.
#   ./multistart2.sh K FIRST_SEED LAST_SEED SECONDS OUTDIR [MAXW] [PLATEAU]
set -euo pipefail
k=$1; first=$2; last=$3; secs=$4; out=$5; maxw=${6:-18}; plateau=${7:-0.4}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
for seed in $(seq "$first" "$last"); do
  python3 "$here/tableau.py" "$k" 10 "$seed" "$out/start_$seed.mm" --random-start > /dev/null
  RESYNTH_BUDGET=20000 timeout $((secs + 300)) python3 "$here/resynth2.py" \
    "$out/start_$seed.mm" "$out/rs_$seed.mm" "$secs" "$seed" "$maxw" "$plateau" > "$out/rs_$seed.log" 2>&1 || true
  echo "seed $seed: $(head -1 "$out/rs_$seed.log") -> $(tail -1 "$out/rs_$seed.log")"
done
