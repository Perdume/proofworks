#!/usr/bin/env bash
# For each "LEVELS:N0" spec: find a (1bar,2)-LA with N0 rows, then N0-1, ... until an
# attempt fails within SECS (examples/hunt.rs, one thread).
#   hunt_down.sh HUNT_BIN OUTDIR SECS SEED "2^30:20" ["3^7:21" ...]
set -u
bin="$1"; out="$2"; secs="$3"; seed="$4"; shift 4
mkdir -p "$out"
for spec in "$@"; do
  lv="${spec%%:*}"; n="${spec##*:}"
  while [ "$n" -gt 1 ]; do
    f="$out/LA_${n}_${lv}.la"
    if "$bin" "$lv" 2 "$n" "$secs" 1 "$seed" 4000000000 1.0 0.05 1000000 30 > "$f.tmp" 2>> "$out/log.txt"; then
      mv "$f.tmp" "$f"; echo "$lv N=$n found $(date -u +%H:%M:%S)" >> "$out/progress.txt"; n=$((n - 1))
    else
      rm -f "$f.tmp"; echo "$lv N=$n not found in ${secs}s $(date -u +%H:%M:%S)" >> "$out/progress.txt"; break
    fi
  done
done
