#!/usr/bin/env python3
"""SAT search for a binary CA(N; t, k, 2) that is a union of N / 2^d cosets of
a d-dimensional linear code: rows are V_i xor c for c in span(G), with G a
d x k generator and V_i the coset leaders (V_0 = 0). Equivalently, the array
is invariant under complementing the column sets given by the codewords.

d = 1 with G = all ones is the fold-over case.

usage: flip_sat.py N t k d [--conflicts C] [-o OUT.ca]
"""
import argparse
import itertools
import sys
import time

from pysat.solvers import Solver

ap = argparse.ArgumentParser()
ap.add_argument("N", type=int)
ap.add_argument("t", type=int)
ap.add_argument("k", type=int)
ap.add_argument("d", type=int)
ap.add_argument("--conflicts", type=int, default=0)
ap.add_argument("-o", "--out")
a = ap.parse_args()
N, t, k, d = a.N, a.t, a.k, a.d
assert N % (1 << d) == 0
m = N >> d
nv = 0


def new():
    global nv
    nv += 1
    return nv


cl = []
G = [[new() for _ in range(k)] for _ in range(d)]
V = [[new() for _ in range(k)] for _ in range(m)]


def xor2(p, q):
    y = new()
    cl.extend([[-y, p, q], [-y, -p, -q], [y, -p, q], [y, p, -q]])
    return y


# cell literal for row (i, j): V_i xor (xor of G_b for bits b of j)
code = {}
for j in range(1 << d):
    for c in range(k):
        acc = None
        for b in range(d):
            if j >> b & 1:
                acc = G[b][c] if acc is None else xor2(acc, G[b][c])
        code[(j, c)] = acc
cell = {}
for i in range(m):
    for j in range(1 << d):
        for c in range(k):
            cell[(i * (1 << d) + j, c)] = V[i][c] if code[(j, c)] is None else xor2(V[i][c], code[(j, c)])
for c in range(k):
    cl.append([-V[0][c]])  # V_0 = 0 (translate the whole array)
for cols in itertools.combinations(range(k), t):
    for p in itertools.product((0, 1), repeat=t):
        ms = []
        for r in range(N):
            y = new()
            ms.append(y)
            for c, b in zip(cols, p):
                cl.append([-y, cell[(r, c)] if b else -cell[(r, c)]])
        cl.append(ms)
print("vars %d clauses %d" % (nv, len(cl)), flush=True)
s = Solver(name="cadical195", bootstrap_with=cl)
if a.conflicts:
    s.conf_budget(a.conflicts)
t0 = time.time()
res = s.solve_limited()
dt = time.time() - t0
print("result %s after %.1fs" % ({True: "SAT", False: "UNSAT", None: "BUDGET"}[res], dt), flush=True)
if res:
    model = set(l for l in s.get_model() if l > 0)
    arr = [[1 if cell[(r, c)] in model else 0 for c in range(k)] for r in range(N)]
    for cols in itertools.combinations(range(k), t):
        assert len({tuple(row[c] for c in cols) for row in arr}) == 2 ** t
    gen = ["".join("1" if G[b][c] in model else "0" for c in range(k)) for b in range(d)]
    text = "# flip_sat.py %s: union of %d cosets of the code spanned by %s (CaDiCaL, %.1fs)\nca %d %d %d 2\n" % (
        " ".join(sys.argv[1:]), m, ",".join(gen), dt, N, t, k)
    text += "".join("".join(map(str, row)) + "\n" for row in arr)
    if a.out:
        open(a.out, "w").write(text)
    else:
        sys.stdout.write(text)
sys.exit(0 if res else 1)
