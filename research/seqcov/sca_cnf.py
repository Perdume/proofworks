#!/usr/bin/env python3
"""CNF for "is there a sequence covering array SCA(N; t, v)?": N permutations of v events such that
every ordered t-tuple of distinct events appears as a subsequence of some row. t = 3 or 4.

Variables: y[r][a][b] (a < b) = "a comes before b in row r"; before(a,b) = y or its negation.
Row r is a linear order: transitivity clauses before(a,b) & before(b,c) -> before(a,c).
Coverage: for each ordered tuple, some row r with an aux z -> all consecutive befores.
Symmetry breaking (each keeps at least one solution of any SCA):
  * row 0 is the identity order (relabel events),
  * rows 1..N-1 are in non-decreasing lexicographic order of their y vectors (rows are interchangeable).
Optional redundant constraints (--card, t = 3 only): every ordered pair (a, b) precedes in at least 3 rows, because the
three orders c<a<b, a<c<b, a<b<c of any third event c each need a row with a before b. Encoded as "every N-2 rows contain
a row with a before b" (and the same for b before a).
usage: sca_cnf.py N t v [--card] [-o OUT.cnf]
"""
import argparse, itertools, sys


def build(N, t, v, card=False):
    nv = [0]
    cl = []

    def new():
        nv[0] += 1
        return nv[0]

    pairs = [(a, b) for a in range(v) for b in range(a + 1, v)]
    y = [{p: new() for p in pairs} for _ in range(N)]

    def before(r, a, b):
        return y[r][(a, b)] if a < b else -y[r][(b, a)]

    for r in range(N):
        for a, b, c in itertools.permutations(range(v), 3):
            cl.append([-before(r, a, b), -before(r, b, c), before(r, a, c)])
    for p in pairs:
        cl.append([y[0][p]])
    # lex order of rows 1..N-1 on the y vector (standard lex-leader chain with equality aux)
    order = pairs
    for r in range(1, N - 1):
        A, B = [y[r][p] for p in order], [y[r + 1][p] for p in order]
        eq = [new() for _ in order]          # eq[i]: A[:i+1] == B[:i+1]
        # A <=lex B
        cl.append([-A[0], B[0]])
        for i in range(len(order)):
            a, b, e = A[i], B[i], eq[i]
            prev = eq[i - 1] if i else None
            # e -> (prev and a == b)
            if prev:
                cl.append([-e, prev])
            cl.append([-e, -a, b]); cl.append([-e, a, -b])
            # (prev and a == b) -> e
            base = [-prev] if prev else []
            cl.append(base + [-a, -b, e]); cl.append(base + [a, b, e])
            if i + 1 < len(order):
                cl.append([-e, -A[i + 1], B[i + 1]])
    if card and t == 3 and v >= 3:
        for p in pairs:
            for rows in itertools.combinations(range(N), N - 2):
                cl.append([y[r][p] for r in rows])
                cl.append([-y[r][p] for r in rows])
    for tup in itertools.permutations(range(v), t):
        zs = []
        for r in range(N):
            z = new()
            zs.append(z)
            for i in range(t - 1):
                cl.append([-z, before(r, tup[i], tup[i + 1])])
        cl.append(zs)
    return nv[0], cl


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("N", type=int); ap.add_argument("t", type=int); ap.add_argument("v", type=int)
    ap.add_argument("--card", action="store_true")
    ap.add_argument("-o", "--out")
    a = ap.parse_args()
    nvars, cls = build(a.N, a.t, a.v, a.card)
    out = open(a.out, "w") if a.out else sys.stdout
    out.write(f"c SCA(N={a.N}; t={a.t}, v={a.v}) existence\np cnf {nvars} {len(cls)}\n")
    out.write("".join(" ".join(map(str, c)) + " 0\n" for c in cls))
    print(f"SCA N={a.N} t={a.t} v={a.v}: vars={nvars} clauses={len(cls)}", file=sys.stderr)
