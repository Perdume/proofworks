#!/usr/bin/env python3
"""Start list for crates/covarr/examples/extend2.rs from the living covering array table.

usage: make_list.py CA_TOOLS T V KMIN KMAX [STEPS]

CA_TOOLS is a clone of github.com/chrispbsmolen/ca-tools (table/ca_frame.csv,
table/arrays/). Prints one line `path t v b1 .. bS` for every table entry of
strength T on V symbols with KMIN <= k <= KMAX whose array file is present,
b_j being the best known size for k + j columns (the N of the smallest listed
k' >= k + j). S is STEPS (default 60), fewer when the table ends earlier.
"""
import csv
import os
import sys

if len(sys.argv) < 6:
    sys.exit(__doc__)
root, t, v, kmin, kmax = sys.argv[1], *map(int, sys.argv[2:6])
steps = int(sys.argv[6]) if len(sys.argv) > 6 else 60
best, ref = {}, {}
for r in csv.DictReader(open(os.path.join(root, "table", "ca_frame.csv"))):
    if int(r["t"]) == t and int(r["v"]) == v:
        k, n = int(r["k"]), int(r["N"])
        best[k] = n
        ref[k] = r["get_ref"]
ks = sorted(best)


def best_at(k):
    later = [x for x in ks if x >= k]
    return best[later[0]] if later else None


for k in ks:
    if not kmin <= k <= kmax or not ref[k].startswith("table/arrays/"):
        continue
    path = os.path.join(root, ref[k])
    if not os.path.exists(path):
        continue
    bs = []
    for j in range(1, steps + 1):
        b = best_at(k + j)
        if b is None:
            break
        bs.append(b)
    if bs:
        print(path, t, v, *bs)
