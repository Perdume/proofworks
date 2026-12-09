#!/usr/bin/env python3
"""Independent cross-check of `ramsey swap` on random subgraphs.

For a random graph G of data/r55_42some.g6 and a random set D of k vertices,
H = G - D. This script encodes "add r new vertices to H without a
monochromatic K5" directly from the definition (one clause per candidate K5
that contains at least one new vertex), counts all labelled solutions with
CaDiCaL (PySAT) and blocking clauses, and compares with `ramsey swap-at`:

  * r = 1: number of one-vertex extensions ("ones");
  * r = k: labelled re-extensions = k! * reext (no two new vertices can have
    the same neighbourhood in a (5,5)-graph of this order, so every unordered
    solution has exactly k! labellings);
  * r = k + 1: must be 0 on both sides ("up").

    python3 research/ramsey/crosscheck_swap.py --samples 200 --k 2 --seed 1
"""
import argparse
import itertools
import math
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "ramsey")
DATA = os.path.join(ROOT, "crates", "ramsey", "data", "r55_42some.g6")


def parse_g6(line):
    b = [c - 63 for c in line.strip().encode()]
    n = b[0]
    bits = []
    for x in b[1:]:
        for i in range(5, -1, -1):
            bits.append((x >> i) & 1)
    adj = [[False] * n for _ in range(n)]
    k = 0
    for j in range(1, n):
        for i in range(j):
            if bits[k]:
                adj[i][j] = adj[j][i] = True
            k += 1
    return n, adj


def count_models(nv, clauses, cap=100000):
    from pysat.solvers import Solver
    s = Solver(name="cadical195", bootstrap_with=clauses)
    c = 0
    while s.solve():
        m = s.get_model()
        c += 1
        s.add_clause([-x for x in m[:nv]])
        if c >= cap:
            break
    s.delete()
    return c


def extension_cnf(hadj, m, r):
    """Variables: x[a][v] = a*m + v + 1 (new a ~ old v), then e[a][b] for a < b."""
    nv = r * m
    e = {}
    for a in range(r):
        for b in range(a + 1, r):
            nv += 1
            e[(a, b)] = nv
    x = lambda a, v: a * m + v + 1  # noqa: E731
    # old 4-, 3-, 2-, 1-subsets that are cliques / independent sets in H
    cache = {}

    def subsets(size, want_edge):
        key = (size, want_edge)
        if key not in cache:
            cache[key] = [Y for Y in itertools.combinations(range(m), size)
                          if all(hadj[u][v] == want_edge for u, v in itertools.combinations(Y, 2))]
        return cache[key]

    clauses = []
    for xs in range(1, min(r, 5) + 1):
        for X in itertools.combinations(range(r), xs):
            ysize = 5 - xs
            for red in (True, False):
                lits_new = [e[(a, b)] for a, b in itertools.combinations(X, 2)]
                for Y in subsets(ysize, red) if ysize >= 1 else [()]:
                    lits = [x(a, y) for a in X for y in Y] + lits_new
                    # red K5 forbidden: some pair is blue; blue K5 forbidden: some pair is red
                    clauses.append([-l for l in lits] if red else list(lits))
    return nv, clauses


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--samples", type=int, default=100)
    ap.add_argument("--k", type=int, default=2)
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()
    graphs = [line.strip() for line in open(DATA) if line.strip()]
    rng = random.Random(a.seed)
    bad = 0
    tot = {"ones": 0, "reext": 0}
    for i in range(a.samples):
        gi = rng.randrange(len(graphs))
        n, adj = parse_g6(graphs[gi])
        D = sorted(rng.sample(range(n), a.k))
        keep = [v for v in range(n) if v not in D]
        m = len(keep)
        hadj = [[adj[u][v] for v in keep] for u in keep]
        ones = count_models(*extension_cnf(hadj, m, 1))
        re_lab = count_models(*extension_cnf(hadj, m, a.k))
        up_lab = count_models(*extension_cnf(hadj, m, a.k + 1))
        out = subprocess.run([BIN, "swap-at", "5", "5", DATA, str(gi + 1)] + [str(d) for d in D],
                             capture_output=True, text=True, check=True).stdout.split()
        r = {kv.split("=")[0]: int(kv.split("=")[1]) for kv in out}
        ok = (r["ones"] == ones and r["reext"] * math.factorial(a.k) == re_lab and r["up"] == 0 and up_lab == 0)
        tot["ones"] += ones
        tot["reext"] += r["reext"]
        if not ok:
            bad += 1
            print(f"MISMATCH graph {gi + 1} D={D}: rust {r} sat ones={ones} reext_labelled={re_lab} up={up_lab}")
    print(f"k={a.k}: {a.samples} random subgraphs, {bad} mismatches; "
          f"one-vertex extensions {tot['ones']}, re-extensions {tot['reext']} (unordered), 0 extensions to 43 on both sides"
          if bad == 0 else f"k={a.k}: {bad} mismatches")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
