"""Run one hdfast chunk [LO, N) and append it to a search log in run_search.py's format.

    python3 run_range.py HDFAST POLY WIDTH W LO N LOG

run_search.py grows one search from where its log leaves off; this runs a given range
instead, so that several machines can split the remaining degrees of one weight between
them (workers/op20_worker2.sh). Every run is one block of a log, and logcov.coverage
merges the blocks of all the machines' logs, so a lower bound only counts degrees some run
enumerated. A run that finds multiples prints them as HIT lines; the witness file is
written once the merged logs cover every degree below the smallest one (merge step).
"""
import datetime
import os
import subprocess
import sys


def main():
    exe, poly, width, w, lo, n, log = sys.argv[1:8]
    cmd = [exe, poly, width, w, n, "--lo", lo] + os.environ.get("HD_FAST_ARGS", "").split()
    start = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    p = subprocess.run(cmd, capture_output=True, text=True)
    with open(log, "a") as f:
        f.write(f"### {start} $ {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}\n")
        f.write("".join(line + "\n" for line in p.stderr.splitlines() if not line.startswith("  ")))
        f.write(p.stdout)
    res = [line for line in p.stdout.splitlines() if line.startswith("RESULT")]
    print(res[-1] if res else f"w={w} [{lo}, {n}): hdfast failed ({p.returncode})", flush=True)
    sys.exit(0 if res and p.returncode == 0 else 1)


main()
