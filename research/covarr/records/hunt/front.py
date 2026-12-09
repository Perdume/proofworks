#!/usr/bin/env python3
"""Verified arrays below the living covering array table, from search output.

usage: front.py CA_TOOLS DIR...

Reads every *.ca under each DIR (two levels deep), keeps those with fewer rows
than the best known size for their (t, k, v) (the N of the smallest listed
k' >= k in CA_TOOLS/table/ca_frame.csv), drops any beaten by another with as
many columns and no more rows, checks the rest with `covarr verify`, and
prints `t v k N previous path | first comment line` for each, sorted.
Build covarr first: cargo build --release -p covarr
"""
import csv
import glob
import os
import subprocess
import sys

if len(sys.argv) < 3:
    sys.exit(__doc__)
root = subprocess.run(["git", "-C", os.path.dirname(os.path.abspath(__file__)), "rev-parse", "--show-toplevel"],
                      capture_output=True, text=True).stdout.strip()
covarr = os.path.join(root, "target", "release", "covarr")
best = {}
for r in csv.DictReader(open(os.path.join(sys.argv[1], "table", "ca_frame.csv"))):
    best.setdefault((int(r["t"]), int(r["v"])), {})[int(r["k"])] = int(r["N"])


def best_at(t, v, k):
    d = best.get((t, v), {})
    later = [x for x in d if x >= k]
    return d[min(later)] if later else None


found = {}
for d in sys.argv[2:]:
    for f in glob.glob(os.path.join(d, "*.ca")) + glob.glob(os.path.join(d, "*", "*.ca")):
        note, hdr = "", None
        for line in open(f):
            if line.startswith("#"):
                note = note or line[1:].strip()
            elif line.strip():
                hdr = line.split()
                break
        if not hdr or hdr[0] != "ca" or hdr[3] == "levels":
            continue
        n, t, k, v = map(int, hdr[1:5])
        b = best_at(t, v, k)
        if b is None or n >= b:
            continue
        if (t, v, k) not in found or n < found[(t, v, k)][0]:
            found[(t, v, k)] = (n, b, f, note)
for (t, v, k), (n, b, f, note) in sorted(found.items()):
    if any(key[:2] == (t, v) and key[2] >= k and x[0] <= n and key != (t, v, k) for key, x in found.items()):
        continue
    ok = subprocess.run([covarr, "verify", f], capture_output=True).returncode == 0
    print("%d %d %d %d %d %s | %s" % (t, v, k, n, b, f, note) if ok else "FAILS VERIFY: " + f)
