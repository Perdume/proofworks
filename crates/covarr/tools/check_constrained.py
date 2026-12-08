#!/usr/bin/env python3
"""Independent check of a constrained test table (no shared code with covarr).

Model: PICT file restricted to the benchmark subset: parameter lines
`Name: a, b, c` and constraints `NOT ([P] = "x" AND [Q] = "y" ...);`.
A t-tuple must be covered iff some full valid row contains it; that is
decided by a small backtracking search. Every row must be valid.

usage: check_constrained.py MODEL TSV T
"""
import itertools
import re
import sys

model, tsv, t = sys.argv[1], sys.argv[2], int(sys.argv[3])
params, forbids = [], []
for line in open(model):
    line = line.strip()
    if not line:
        continue
    if line.startswith("NOT"):
        terms = re.findall(r'\[([^\]]+)\]\s*=\s*"([^"]*)"', line)
        forbids.append(terms)
    else:
        name, vals = line.split(":", 1)
        params.append((name.strip(), [v.strip() for v in vals.split(",")]))
pidx = {n: i for i, (n, _) in enumerate(params)}
vidx = [{v: j for j, v in enumerate(vs)} for _, vs in params]
fb = [[(pidx[p], vidx[pidx[p]][x]) for p, x in f] for f in forbids]
k = len(params)


def violates(assign):
    """True if some forbidden combination is fully present in the partial assignment."""
    return any(all(assign.get(c) == x for c, x in f) for f in fb)


forbid_cols = sorted({c for f in fb for c, _ in f})
# Connected components of the "appear in the same forbidden combination" graph:
# a partial assignment extends to a valid row iff it extends inside each
# component it touches (untouched components are checked once, below).
comp = {c: c for c in forbid_cols}


def find(c):
    while comp[c] != c:
        comp[c] = comp[comp[c]]
        c = comp[c]
    return c


for f in fb:
    for (a, _), (b, _) in zip(f, f[1:]):
        comp[find(a)] = find(b)
members = {}
for c in forbid_cols:
    members.setdefault(find(c), []).append(c)
memo = {}


def violates_in(assign, forbids):
    return any(all(assign.get(c) == x for c, x in f) for f in forbids)


def comp_extendable(root, assign):
    cols = members[root]
    forbids = [f for f in fb if find(f[0][0]) == root]
    key = (root, tuple(sorted((c, x) for c, x in assign.items() if c in cols)))
    if key in memo:
        return memo[key]
    a = dict(key[1])
    free = [c for c in cols if c not in a]

    def rec(i):
        if violates_in(a, forbids):
            return False
        if i == len(free):
            return True
        c = free[i]
        for x in range(len(params[c][1])):
            a[c] = x
            ok = rec(i + 1)
            del a[c]
            if ok:
                return True
        return False

    memo[key] = rec(0)
    return memo[key]


def extendable(assign):
    if violates(assign):
        return False
    roots = {find(c) for c in assign if c in comp}
    return all(comp_extendable(r, assign) for r in roots)


if not all(comp_extendable(r, {}) for r in members):
    print("model has no valid row")
    sys.exit(1)


lines = [l.rstrip("\n").split("\t") for l in open(tsv) if l.strip()]
header = lines[0]
order = [pidx[h] for h in header]
rows = []
bad = 0
for l in lines[1:]:
    r = [None] * k
    for j, cell in enumerate(l):
        r[order[j]] = vidx[order[j]][cell]
    if violates(dict(enumerate(r))):
        bad += 1
    rows.append(r)
missing = 0
required = 0
for s in itertools.combinations(range(k), t):
    seen = set(tuple(r[c] for c in s) for r in rows)
    for tup in itertools.product(*(range(len(params[c][1])) for c in s)):
        if tup in seen:
            required += 1
            continue
        if extendable(dict(zip(s, tup))):
            required += 1
            missing += 1
print("%s: %d rows, %d invalid, %d of %d coverable %d-tuples missing" % (tsv, len(rows), bad, missing, required, t))
sys.exit(0 if bad == 0 and missing == 0 else 1)
