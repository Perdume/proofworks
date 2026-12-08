#!/usr/bin/env python3
"""Scan a fold-over family for CA(32;4,13,2). arXiv:1711.10040 splits such an
array as [A,0; B,1] with A, B two CA(16;3,12,2); this script looks only at the
special case B = ~A: [A,0; ~A,1] is a CA(32;4,13,2) iff A (16x12) has
strength 3 and A u ~A has strength 4 on its 12 columns. Taking 12 rows of B from the Plackett-Burman
design PB12 with a 12th column given by a row-complement pattern S makes the
second condition automatic; the 4 remaining rows must cover what is missing.
This script reports, for every S, the per-triple deficiency of the 12 rows."""
import itertools
QR = {1, 3, 4, 5, 9}
gen = [1 if j in QR or j == 0 else 0 for j in range(11)]  # x_0 = 1 (Paley I, normalized)
pb = [[gen[(j - i) % 11] for j in range(11)] for i in range(11)] + [[0] * 11]
triples = list(itertools.combinations(range(11), 3))
def strength3(rows, cols):
    for tr in itertools.combinations(range(cols), 3):
        if len({tuple(r[c] for c in tr) for r in rows}) < 8:
            return False
    return True
print("PB12 strength 3:", strength3(pb, 11))
best = None
hist = {}
for S in range(1 << 12):
    rows = []
    for i, r in enumerate(pb):
        if S >> i & 1:
            rows.append([1 - x for x in r] + [1])
        else:
            rows.append(r + [0])
    worst, total = 0, 0
    for tr in itertools.combinations(range(12), 3):
        m = 8 - len({tuple(r[c] for c in tr) for r in rows})
        worst = max(worst, m)
        total += m
    hist[worst] = hist.get(worst, 0) + 1
    if worst <= 4 and (best is None or total < best[0]):
        best = (total, S)
print("worst-deficiency histogram:", dict(sorted(hist.items())))
print("best S with every triple missing <= 4 patterns:", best)
