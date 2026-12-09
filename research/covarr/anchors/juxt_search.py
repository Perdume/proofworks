#!/usr/bin/env python3
"""Juxtaposition search for CA(2n; t, k, 2) = [A, 0; B, 1] (arXiv:1711.10040).

Samples many A = CA(n; t-1, k-1, 2) (SAT with random cell assumptions for
diversity), and for each A asks CaDiCaL for a partner B: B has strength t-1
and covers every t-pattern on the k-1 free columns that A misses.

usage: juxt_search.py n t k [--tries M] [--b-timeout SECS] [--seed S] [-o OUT.ca]
"""
import argparse
import itertools
import random
import sys
import threading
import time

from pysat.card import CardEnc, EncType
from pysat.solvers import Solver

ap = argparse.ArgumentParser()
ap.add_argument("n", type=int, help="rows of A (the block with last column 0)")
ap.add_argument("--nb", type=int, default=0, help="rows of B (default: n)")
ap.add_argument("t", type=int)
ap.add_argument("k", type=int)
ap.add_argument("--tries", type=int, default=1000000)
ap.add_argument("--b-timeout", type=float, default=20)
ap.add_argument("--fix", type=int, default=24, help="random cells fixed when sampling A")
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--hours", type=float, default=1.0)
ap.add_argument("--min-cov", type=int, default=0, help="skip A covering fewer t-patterns on the free columns")
ap.add_argument("--weights", help="lo,hi: ones per column of A and of B (e.g. 7,9 when every column of the full array is balanced)")
ap.add_argument("-o", "--out")
a = ap.parse_args()
n, t, k = a.n, a.t, a.k
nb = a.nb or n
f = k - 1
rnd = random.Random(a.seed)


class Enc:
    def __init__(self, rows):
        self.nv = 0
        self.cl = []
        self.x = [[self.new() for _ in range(f)] for _ in range(rows)]

    def new(self):
        self.nv += 1
        return self.nv

    def lit(self, r, c, b):
        return self.x[r][c] if b else -self.x[r][c]

    def cover(self, rows, cols, p):
        ms = []
        for r in rows:
            m = self.new()
            ms.append(m)
            for c, b in zip(cols, p):
                self.cl.append([-m, self.lit(r, c, b)])
        self.cl.append(ms)

    def lex(self, u, v):
        e = self.new()
        self.cl.append([e])
        for i, (ui, vi) in enumerate(zip(u, v)):
            self.cl.append([-e, -ui, vi])
            if i + 1 < len(u):
                e2 = self.new()
                self.cl.append([-e, ui, vi, e2])
                self.cl.append([-e, -ui, -vi, e2])
                e = e2


def strength_enc(rows, extra_rows_lex=True, colex=False, zero_row=False):
    e = Enc(rows)
    for cols in itertools.combinations(range(f), t - 1):
        for p in itertools.product((0, 1), repeat=t - 1):
            e.cover(range(rows), cols, p)
    if extra_rows_lex:
        for r in range(rows - 1):
            e.lex(e.x[r], e.x[r + 1])
    if zero_row:
        for c in range(f):
            e.cl.append([-e.x[0][c]])
    if colex:
        for c in range(f - 1):
            e.lex([e.x[r][c] for r in range(rows)], [e.x[r][c + 1] for r in range(rows)])
    if a.weights:
        lo, hi = map(int, a.weights.split(","))
        for c in range(f):
            lits = [e.x[r][c] for r in range(rows)]
            for card in ("atleast", "atmost"):
                enc = getattr(CardEnc, card)(lits=lits, bound=lo if card == "atleast" else hi, top_id=e.nv, encoding=EncType.seqcounter)
                e.nv = max(e.nv, enc.nv)
                e.cl.extend(enc.clauses)
    return e


# A: row 0 zero, rows and columns lex-ordered (sound for A alone; B is then free).
ea = strength_enc(n, True, True, True)
sa = Solver(name="cadical195", bootstrap_with=ea.cl)
t_end = time.time() + a.hours * 3600
stats = {"A": 0, "B_unsat": 0, "B_timeout": 0}
seen = set()
for it in range(a.tries):
    if time.time() > t_end:
        break
    assum = []
    for _ in range(a.fix):
        r, c = rnd.randrange(1, n), rnd.randrange(f)
        assum.append(ea.x[r][c] if rnd.random() < 0.5 else -ea.x[r][c])
    if not sa.solve(assumptions=assum):
        a.fix = max(0, a.fix - 1)
        continue
    m = set(l for l in sa.get_model() if l > 0)
    A = [tuple(1 if ea.x[r][c] in m else 0 for c in range(f)) for r in range(n)]
    key = tuple(A)
    if key in seen:
        a.fix += 1
        continue
    seen.add(key)
    haves = [(cols, {tuple(row[c] for c in cols) for row in A}) for cols in itertools.combinations(range(f), t)]
    cov = sum(len(h) for _, h in haves)
    stats["cov_max"] = max(stats.get("cov_max", 0), cov)
    if cov < a.min_cov:
        stats["skipped"] = stats.get("skipped", 0) + 1
        continue
    stats["A"] += 1
    eb = strength_enc(nb, True, False, False)
    for cols, have in haves:
        for p in itertools.product((0, 1), repeat=t):
            if p not in have:
                eb.cover(range(nb), cols, p)
    sb = Solver(name="cadical195", bootstrap_with=eb.cl)
    timer = threading.Timer(a.b_timeout, sb.interrupt)
    timer.start()
    res = sb.solve_limited(expect_interrupt=True)
    timer.cancel()
    if res is None:
        stats["B_timeout"] += 1
    elif res is False:
        stats["B_unsat"] += 1
    else:
        mb = set(l for l in sb.get_model() if l > 0)
        B = [tuple(1 if eb.x[r][c] in mb else 0 for c in range(f)) for r in range(nb)]
        arr = [list(r) + [0] for r in A] + [list(r) + [1] for r in B]
        for cols in itertools.combinations(range(k), t):
            assert len({tuple(row[c] for c in cols) for row in arr}) == 2 ** t
        text = "# juxt_search.py %s: A sample %d\nca %d %d %d 2\n" % (" ".join(sys.argv[1:]), stats["A"], n + nb, t, k)
        text += "".join("".join(map(str, r)) + "\n" for r in arr)
        print("FOUND after %d A samples" % stats["A"], flush=True)
        if a.out:
            open(a.out, "w").write(text)
        else:
            sys.stdout.write(text)
        sys.exit(0)
    sb.delete()
    if stats["A"] % 1 == 0:
        print("stats %s cov=%d fix=%d %.0fs" % (stats, cov, a.fix, time.time() - t_end + a.hours * 3600), flush=True)
print("not found: %s" % stats, flush=True)
sys.exit(1)
