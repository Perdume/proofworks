#!/usr/bin/env python3
"""SAT search for a binary covering array CA(N; t, k, 2) with CaDiCaL (python-sat).

usage: sat_ca.py N t k [--split] [--no-collex] [--timeout SECS] [-o OUT.ca]

--foldover (with --split) also requires B = ~A (rows closed under complement);
row order is then broken inside A only.

--split fixes the last column to 0 on rows 0..N/2-1 and 1 on the rest, the
juxtaposition [A, 0; B, 1] used by arXiv:1711.10040 (CAN(4,13,2) = 32): then A
and B must each have strength t-1 on the other k-1 columns and A u B strength t.

Symmetry breaking (all three hold for the lex-least array of each orbit under
row permutations inside each block, permutations and complements of the free
columns, reading the array row by row, so together they are sound):
  * row 0 is all zeros on the free columns,
  * rows are lexicographically non-decreasing inside each block,
  * free columns are lexicographically non-decreasing top to bottom (--no-collex drops this).

A model is decoded, re-checked here by brute force, and written as a covarr
certificate; `covarr verify` and tools/verify_ca.py re-check it independently.
"""
import argparse
import itertools
import sys
import threading
import time

from pysat.card import CardEnc, EncType
from pysat.solvers import Solver

ap = argparse.ArgumentParser()
ap.add_argument("N", type=int)
ap.add_argument("t", type=int)
ap.add_argument("k", type=int)
ap.add_argument("--split", action="store_true")
ap.add_argument("--no-collex", action="store_true")
ap.add_argument("--sizes", help="with --split: block sizes A,B (default N/2,N/2)")
ap.add_argument("--balanced", action="store_true", help="every free column has exactly N/2 ones")
ap.add_argument("--distances", help="lo,hi: Hamming distance between any two columns (the split column included) within [lo, hi]")
ap.add_argument("--foldover", action="store_true", help="with --split: B is the complement of A")
ap.add_argument("--timeout", type=float, default=3600)
ap.add_argument("--solver", default="cadical195")
ap.add_argument("--order", type=int, default=0,
                help="with --split: prescribe a column automorphism made of (k-1)/ORDER cycles of length ORDER on the free columns; rows of each block form orbits of size ORDER plus N/2 mod ORDER invariant rows (no lex symmetry breaking then)")
ap.add_argument("-o", "--out")
a = ap.parse_args()
N, t, k = a.N, a.t, a.k
free = k - 1 if a.split else k
na = int(a.sizes.split(",")[0]) if a.sizes else N // 2
blocks = [(0, na), (na, N)] if a.split else [(0, N)]

nv = 0


def new():
    global nv
    nv += 1
    return nv


x = [[new() for _ in range(free)] for _ in range(N)]
clauses = []


def lit(r, c, bit):
    return x[r][c] if bit else -x[r][c]


def cover(rows, cols, pattern):
    """Some row in `rows` shows `pattern` on free columns `cols`."""
    ms = []
    for r in rows:
        m = new()
        ms.append(m)
        for c, b in zip(cols, pattern):
            clauses.append([-m, lit(r, c, b)])
    clauses.append(ms)


all_rows = list(range(N))
for cols in itertools.combinations(range(free), t):
    for p in itertools.product((0, 1), repeat=t):
        cover(all_rows, cols, p)
if a.split:
    # t-sets that include the fixed last column: strength t-1 inside each block.
    for bi, (lo, hi) in enumerate(blocks):
        rows = list(range(lo, hi))
        for cols in itertools.combinations(range(free), t - 1):
            for p in itertools.product((0, 1), repeat=t - 1):
                cover(rows, cols, p)


def lex_leq(u, v):
    """u <=_lex v for two equal-length lists of literals."""
    e = new()
    clauses.append([e])
    for i, (ui, vi) in enumerate(zip(u, v)):
        clauses.append([-e, -ui, vi])
        if i + 1 < len(u):
            e2 = new()
            clauses.append([-e, ui, vi, e2])
            clauses.append([-e, -ui, -vi, e2])
            e = e2


if a.order:
    assert a.split and free % a.order == 0, "free columns must split into cycles"
    d = a.order
    perm = [(c // d) * d + (c % d + 1) % d for c in range(free)]  # cycles (0..d-1)(d..2d-1)...

    def eq(l1, l2):
        clauses.append([-l1, l2])
        clauses.append([l1, -l2])

    for lo, hi in blocks:
        orbits = (hi - lo) // d
        for o in range(orbits):
            base = lo + o * d
            for j in range(1, d):
                for c in range(free):
                    eq(x[base + j][c], x[base + j - 1][perm[c]])  # next row = previous row composed with perm
        for r in range(lo + orbits * d, hi):
            for c in range(free):
                eq(x[r][c], x[r][perm[c]])
for c in range(free) if not a.order else []:
    clauses.append([-x[0][c]])
if a.foldover:
    assert a.split
    h = N // 2
    for r in range(h):
        for c in range(free):
            clauses.append([-x[r][c], -x[h + r][c]])
            clauses.append([x[r][c], x[h + r][c]])
for lo, hi in [] if a.order else blocks[:1] if a.foldover else blocks:
    for r in range(lo, hi - 1):
        lex_leq(x[r], x[r + 1])
if not a.no_collex and not a.order:
    for c in range(free - 1):
        lex_leq([x[r][c] for r in range(N)], [x[r][c + 1] for r in range(N)])

if a.balanced:
    for c in range(free):
        card = CardEnc.equals(lits=[x[r][c] for r in range(N)], bound=N // 2, top_id=nv, encoding=EncType.seqcounter)
        nv = max(nv, card.nv)
        clauses.extend(card.clauses)
if a.distances:
    lo_d, hi_d = map(int, a.distances.split(","))
    for c1 in range(k if a.split else free):
        for c2 in range(c1 + 1, k if a.split else free):
            ys = []
            for r in range(N):
                if c2 == free:  # split column: constant per block
                    bit = 0 if r < na else 1
                    ys.append(x[r][c1] if bit == 0 else -x[r][c1])
                else:
                    y = new()
                    p_, q_ = x[r][c1], x[r][c2]
                    clauses.extend([[-y, p_, q_], [-y, -p_, -q_], [y, -p_, q_], [y, p_, -q_]])
                    ys.append(y)
            # build one after the other: each encoding's auxiliaries start above the previous ones
            card = CardEnc.atleast(lits=ys, bound=lo_d, top_id=nv, encoding=EncType.seqcounter)
            nv = max(nv, card.nv)
            clauses.extend(card.clauses)
            card = CardEnc.atmost(lits=ys, bound=hi_d, top_id=nv, encoding=EncType.seqcounter)
            nv = max(nv, card.nv)
            clauses.extend(card.clauses)
print("vars %d clauses %d" % (nv, len(clauses)), flush=True)
s = Solver(name=a.solver, bootstrap_with=clauses)
timer = threading.Timer(a.timeout, s.interrupt)
timer.start()
t0 = time.time()
res = s.solve_limited(expect_interrupt=True)
timer.cancel()
dt = time.time() - t0
print("result %s after %.1fs" % ({True: "SAT", False: "UNSAT", None: "TIMEOUT"}[res], dt), flush=True)
if res:
    model = set(l for l in s.get_model() if l > 0)
    arr = [[1 if x[r][c] in model else 0 for c in range(free)] for r in range(N)]
    if a.split:
        for r in range(N):
            arr[r].append(0 if r < na else 1)
    for cols in itertools.combinations(range(k), t):
        seen = {tuple(row[c] for c in cols) for row in arr}
        assert len(seen) == 2 ** t, cols
    text = "# sat_ca.py %s (CaDiCaL via python-sat, %.1fs)\nca %d %d %d 2\n" % (" ".join(sys.argv[1:]), dt, N, t, k)
    text += "".join("".join(map(str, row)) + "\n" for row in arr)
    if a.out:
        open(a.out, "w").write(text)
    else:
        sys.stdout.write(text)
sys.exit(0 if res else 1)
