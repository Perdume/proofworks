#!/usr/bin/env python3
"""Minimal residue sets A (mod 2^k) for which the graph argument proves
"every nonconvergent C-trajectory meets A infinitely often", up to size `maxsize`.

    python3 minimal_sets.py K MAXSIZE [--map C]

A set is listed when it is EASY and no proper subset is EASY. A set is marked `lift` when it
is the full preimage of a set mod 2^(k-1) (then it says nothing new)."""
import itertools
import sys
from graph import classify, DOMAIN

k = int(sys.argv[1])
maxsize = int(sys.argv[2])
mapname = sys.argv[4] if len(sys.argv) > 4 and sys.argv[3] == "--map" else "C"
m = 1 << k
dom = DOMAIN[mapname]
res = [r for r in range(m) if dom is None or r % 2 == dom]
easy = set()
minimal = []
for size in range(1, maxsize + 1):
    for A in itertools.combinations(res, size):
        sA = frozenset(A)
        if any(e <= sA for e in easy):
            continue  # superset of a known EASY set: EASY, not minimal
        tag, _ = classify(k, A, mapname)
        if tag != "HARD":
            easy.add(sA)
            minimal.append(A)
half = m // 2
for A in minimal:
    lift = all(((r + half) % m) in A for r in A)
    print("%s mod %d%s" % ("{" + ",".join(map(str, A)) + "}", m, "  (lift of mod %d)" % half if lift else ""))
print("minimal EASY sets of size <= %d: %d" % (maxsize, len(minimal)))
