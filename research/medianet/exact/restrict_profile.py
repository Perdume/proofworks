#!/usr/bin/env python3
"""Restriction profile of a min/max program: fix 1 or 2 inputs to 0/1 and count the gates that
stay "new" on the matching care rows (not constant, not equal to a free input, not equal to an
earlier gate). Each count is an upper bound on the size of the restricted threshold function and,
by add_restrictions in maj_cnf.py, at least that size. Used to sanity-check the restriction table.

usage: restrict_profile.py PROG.mm"""
import itertools, sys
sys.path.insert(0, __import__("os").path.join(__import__("os").path.dirname(__file__), "..", "tools"))
from mmlib import parse
p = parse(open(sys.argv[1]).read())
q = p.to_ssa()
n = p.n
ops = [("min" if mn is not None else "max", a, b) for a, b, mn, mx in q.instrs]
out = q.outputs[0]
# live ops only
live = set(); st = [out]
while st:
    v = st.pop()
    if v >= n and v not in live:
        live.add(v); st += list(ops[v - n][1:])
k = (n + 1) // 2
rows = [r for r in itertools.product((0, 1), repeat=n) if sum(r) in (k - 1, k)]
def vec(rowsel):
    V = {}
    for a in range(n):
        V[a] = tuple(r[a] for r in rowsel)
    for i, (op, a, b) in enumerate(ops):
        d = n + i
        V[d] = tuple((x & y) if op == "min" else (x | y) for x, y in zip(V[a], V[b]))
    return V
print("live", len(live))
for f in (1, 2):
    res = {}
    for F in itertools.combinations(range(n), f):
        for c in itertools.product((0, 1), repeat=f):
            S = [r for r in rows if all(r[a] == b for a, b in zip(F, c))]
            V = vec(S)
            seen = set(V[a] for a in range(n) if a not in F)
            cnt = 0
            for d in sorted(live):
                v = V[d]
                if len(set(v)) < 2 or v in seen: continue
                seen.add(v); cnt += 1
            res.setdefault(sum(c), []).append(cnt)
    for o, l in sorted(res.items()):
        print(f"fix {f} inputs, {o} ones: new gates min {min(l)} max {max(l)} -> elim {len(live)-max(l)}..{len(live)-min(l)}")
