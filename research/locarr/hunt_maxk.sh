#!/usr/bin/env bash
# For each row count N given, add columns while examples/hunt finds a binary (1bar,2)-LA
# with N rows: k = K0, K0+1, ... until an attempt fails within SECS.
#   hunt_maxk.sh HUNT_BIN OUTDIR SECS SEED "N:K0" ["N:K0" ...]
set -u
bin="$1"; out="$2"; secs="$3"; seed="$4"; shift 4
mkdir -p "$out"
for spec in "$@"; do
  n="${spec%%:*}"; k="${spec##*:}"
  while :; do
    f="$out/N${n}_k${k}.la"
    if "$bin" "2^$k" 2 "$n" "$secs" 1 "$seed" 200000000 1.0 0.05 1000000 30 > "$f.tmp" 2>> "$out/log.txt"; then
      mv "$f.tmp" "$f"; echo "N=$n k=$k found $(date -u +%H:%M:%S)" >> "$out/progress.txt"; k=$((k + 1))
    else
      rm -f "$f.tmp"; echo "N=$n k=$k not found in ${secs}s $(date -u +%H:%M:%S)" >> "$out/progress.txt"; break
    fi
  done
done
