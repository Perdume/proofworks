#!/usr/bin/env python3
"""Independent Python generator for the symmetric Ramsey formula.

Same semantics as `ramsey sym-cnf` (crates/ramsey/src/cnf.rs), written
separately so that sym_campaign.py can compare the two clause sets before
trusting either. Vertices 0..k*p-1 form k cycles of length p
(i*p + a -> i*p + (a+1) % p), the rest are fixed. One variable per orbit of
vertex pairs, numbered by first appearance in the scan u < v.

    python3 sym_cnf_ref.py N P K [deg]   # prints vars/clauses summary
"""
import itertools
import sys


def edge_map(n, p, k):
    var = {}

    def V(key):
        if key not in var:
            var[key] = len(var) + 1
        return var[key]

    def ev(u, v):
        if u > v:
            u, v = v, u
        if v < k * p:
            i, a = divmod(u, p)
            j, b = divmod(v, p)
            if i == j:
                d = (b - a) % p
                return V(("W", i, min(d, p - d)))
            return V(("B", i, j, (b - a) % p))
        if u < k * p:
            return V(("C", u // p, v))
        return V(("D", u, v))

    E = [[0] * n for _ in range(n)]
    for u in range(n):
        for v in range(u + 1, n):
            E[u][v] = E[v][u] = ev(u, v)
    return E


def build(n, p, k, deg=None, s=5, t=5, sb=False):
    """sb: False, True (rotations + fixed points), 2 (also cycle sorting) or 3 (finer cycle sorting)."""
    """Return (orbit variable count, total variable count, clause list)."""
    assert n - k * p >= 0
    E = edge_map(n, p, k)
    nedge = max(max(row) for row in E) if n > 1 else 0
    cl = set()
    for S in itertools.combinations(range(n), s):
        vs = sorted({E[a][b] for a, b in itertools.combinations(S, 2)})
        cl.add(tuple(-x for x in vs))
    for S in itertools.combinations(range(n), t):
        vs = sorted({E[a][b] for a, b in itertools.combinations(S, 2)})
        cl.add(tuple(vs))
    clauses = [list(c) for c in cl]
    nv = nedge
    if deg:
        lo, hi = deg
        reps = [i * p for i in range(k)] + list(range(k * p, n))
        for r in reps:
            lits = [E[r][w] for w in range(n) if w != r]
            nv = seqcounter_atmost(lits, hi, nv, clauses)
            nv = seqcounter_atmost([-x for x in lits], (n - 1) - lo, nv, clauses)
    if sb:
        # 1. cycle rotations: X_j = edges (cycle 0, cycle j) by difference, lex-max over rotations
        if p >= 2:
            for j in range(1, k):
                X = [E[0][j * p + d] for d in range(p)]
                for r in range(1, p):
                    nv = lex_geq(X, [X[(d + r) % p] for d in range(p)], nv, clauses)
        # 2. fixed points sorted by their adjacency to the cycles
        for x in range(k * p, n - 1):
            ya = [E[i * p][x] for i in range(k)]
            yb = [E[i * p][x + 1] for i in range(k)]
            nv = lex_geq(yb, ya, nv, clauses)
        # 3. (sb == 2) cycles sorted by their internal circulant vectors
        if sb in (2, 3) and p >= 2:
            half = p // 2
            for i in range(k - 1):
                wa = [E[i * p][i * p + d] for d in range(1, half + 1)]
                wb = [E[(i + 1) * p][(i + 1) * p + d] for d in range(1, half + 1)]
                nv = lex_geq(wb, wa, nv, clauses)
        # 4. (sb == 3) cycles 1..k-1 sorted by (internal vector, edges to cycle 0)
        if sb == 3 and p >= 2:
            half = p // 2

            def V(j):
                return [E[j * p][j * p + d] for d in range(1, half + 1)] + [E[0][j * p + d] for d in range(p)]
            for j in range(1, k - 1):
                nv = lex_geq(V(j + 1), V(j), nv, clauses)
    return nedge, nv, clauses


def lex_geq(x, y, nv, clauses):
    """x >=_lex y with fresh 'equal so far' variables; returns the new variable count."""
    m = len(x)
    if m == 0:
        return nv
    e = {i: nv + i for i in range(1, m)}
    for i in range(m):
        c = [x[i], -y[i]] + ([-e[i]] if i > 0 else [])
        clauses.append(c)
        if i + 1 < m:
            pre = [-e[i]] if i > 0 else []
            clauses.append([-x[i], -y[i], e[i + 1]] + pre)
            clauses.append([x[i], y[i], e[i + 1]] + pre)
    return nv + m - 1


def seqcounter_atmost(lits, K, nv, clauses):
    """Sinz sequential counter for sum(lits) <= K; returns the new variable count."""
    m = len(lits)
    if K >= m:
        return nv
    if K == 0:
        for x in lits:
            clauses.append([-x])
        return nv
    s = [[0] * (K + 1) for _ in range(m)]
    for i in range(m):
        for j in range(1, K + 1):
            nv += 1
            s[i][j] = nv
    for i in range(m):
        x = lits[i]
        clauses.append([-x, s[i][1]])
        if i > 0:
            for j in range(1, K + 1):
                clauses.append([-s[i - 1][j], s[i][j]])
            for j in range(2, K + 1):
                clauses.append([-x, -s[i - 1][j - 1], s[i][j]])
            clauses.append([-x, -s[i - 1][K]])
    return nv


def to_graph6(n, edges):
    adj = set()
    for u, v in edges:
        adj.add((min(u, v), max(u, v)))
    bits = []
    for j in range(1, n):
        for i in range(j):
            bits.append(1 if (i, j) in adj else 0)
    while len(bits) % 6:
        bits.append(0)
    out = [chr(n + 63)]
    for i in range(0, len(bits), 6):
        x = 0
        for b in bits[i:i + 6]:
            x = (x << 1) | b
        out.append(chr(x + 63))
    return "".join(out)


if __name__ == "__main__":
    n, p, k = map(int, sys.argv[1:4])
    deg = (18, 24) if "deg" in sys.argv[4:] else None
    ne, nv, cls = build(n, p, k, deg, sb=3 if "sb3" in sys.argv[4:] else (2 if "sb2" in sys.argv[4:] else ("sb" in sys.argv[4:])))
    print(f"n={n} p={p} k={k} f={n - k * p} orbit_vars={ne} vars={nv} clauses={len(cls)}")
