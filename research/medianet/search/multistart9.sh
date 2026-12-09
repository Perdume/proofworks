#!/usr/bin/env bash
# OP-08 multi-start for median9: many distinct 30-op compare-exchange median networks from
# selhunt.cpp (random greedy + prune, plain 9 inputs), each followed by a short resynth3.py
# run (free fan-out windows, plateau moves). Prints one summary line per start.
#
#   search/multistart9.sh SEEDS SECONDS WORKERS OUTDIR     e.g. 400 30 2 /tmp/ms9
set -euo pipefail
SEEDS=${1:-400}; SECS=${2:-30}; WORKERS=${3:-2}; OUT=${4:-/tmp/ms9}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
g++ -O3 -march=native -o "$OUT/selhunt" "$HERE/selhunt.cpp"
for s in $(seq 1 "$SEEDS"); do timeout 5 "$OUT/selhunt" 9 1 "$s" plain > "$OUT/net_$s.mm" 2>/dev/null || true; done
python3 - "$OUT" <<'PY'
import glob, hashlib, os, sys
out = sys.argv[1]; seen = set(); keep = []
for f in sorted(glob.glob(f"{out}/net_*.mm"), key=lambda x: int(x.rsplit("_", 1)[1][:-3])):
    t = open(f).read()
    body = "\n".join(l for l in t.splitlines() if l.startswith(("cx", "out")))
    h = hashlib.sha1(body.encode()).hexdigest()
    if "live 30" in t and h not in seen:
        seen.add(h); keep.append(f)
open(f"{out}/list.txt", "w").write("\n".join(keep) + "\n")
print(f"{len(keep)} distinct 30-op networks")
PY
run() {
  local w=$1 i=0
  while read -r f; do
    i=$((i + 1)); [ $((i % WORKERS)) -eq "$w" ] || continue
    local o=${f%.mm}_rs
    THREADS=1 RESYNTH_MAXIN=12 python3 "$HERE/resynth3.py" "$f" "$o.mm" "$SECS" "$i" 12 0.3 300 > "$o.log" 2>&1
    echo "$(basename "$f") $(tail -n 1 "$o.log")"
  done < "$OUT/list.txt"
}
for w in $(seq 0 $((WORKERS - 1))); do run "$w" & done
wait
