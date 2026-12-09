#!/usr/bin/env python3
"""Cube-and-conquer split of encode_la.py k N on its first columns.

With row 0 all zeros and rows strictly increasing, column 0 is 0^(N-w0) 1^w0, and
column 1 is sorted inside each block of column 0, column 2 inside each block of
columns 0,1, and so on. Every column has at least s zeros and s ones
(2^s - 2 >= 2(k-1), see encode_la.py), columns increase strictly, and every
interaction of the fixed columns appears in some row, with distinct row sets.
The cubes list every assignment of the first DEPTH columns that passes these
necessary conditions (DEPTH = 2 or 3).

Coverage is not taken on trust: cover.cnf is the base formula plus the negation of
every cube, and it must be unsatisfiable (prove it with kissat + drat-trim, as for
the cubes). So UNSAT of cover.cnf and of every cube_<i>.cnf is a proof that the
base formula is UNSAT.

usage: cubes.py k N OUTDIR [DEPTH]   writes base.cnf, cover.cnf and cubes.txt: one line per cube,
       "<i> <col0> <col1> ... | <unit literals>"; run_cubes.sh appends the units of cube i
       to base.cnf (as unit clauses) to get the formula it solves
"""
import itertools
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))


def smin(k):
    s = 1
    while 2 ** s - 2 < 2 * (k - 1):
        s += 1
    return s


def sorted_in_blocks(col, prev_cols, N):
    """col nondecreasing over each maximal run of rows with equal prefix (prev_cols)."""
    for r in range(1, N):
        if all(c[r] == c[r - 1] for c in prev_cols) and col[r] < col[r - 1]:
            return False
    return True


def rho(cols, picks, N):
    return frozenset(r for r in range(N) if all(cols[c][r] == v for c, v in picks))


def ok_prefix(cols, N):
    """Necessary conditions on the first len(cols) columns (all of them are implied by the base formula)."""
    j = len(cols) - 1
    sets = {}
    for a, b in itertools.combinations(range(len(cols)), 2):
        for u in (0, 1):
            for w in (0, 1):
                s = rho(cols, ((a, u), (b, w)), N)
                if not s:
                    return False
                if s in sets:
                    return False
                sets[s] = (a, b, u, w)
    return True


def candidates(prev, N, s):
    out = []
    for bits in itertools.product((0, 1), repeat=N - 1):
        col = (0,) + bits
        w = sum(col)
        if not s <= w <= N - s:
            continue
        if prev and not prev[-1] < col:
            continue
        if not sorted_in_blocks(col, prev, N):
            continue
        if ok_prefix(prev + [col], N):
            out.append(col)
    return out


def cubes(k, N, depth):
    s = smin(k)
    res = [[]]
    for _ in range(depth):
        nxt = []
        for prev in res:
            for col in candidates(prev, N, s):
                nxt.append(prev + [col])
        res = nxt
    return res


def main():
    k, N, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
    depth = int(sys.argv[4]) if len(sys.argv) > 4 else 2
    os.makedirs(out, exist_ok=True)
    cs = cubes(k, N, depth)
    base = os.path.join(out, "base.cnf")
    subprocess.run([sys.executable, os.path.join(here, "encode_la.py"), str(k), str(N), "-o", base], check=True)
    lines = open(base).read().split("\n")
    hdr_i = next(i for i, l in enumerate(lines) if l.startswith("p cnf"))
    nv, nc = map(int, lines[hdr_i].split()[2:4])
    body = "\n".join(l for l in lines[hdr_i + 1 :] if l) + "\n"
    comments = "\n".join(lines[:hdr_i]) + "\n"
    neg = []
    with open(os.path.join(out, "cubes.txt"), "w") as f:
        for i, cols in enumerate(cs):
            units = [(1 + r * k + c) * (1 if cols[c][r] else -1) for r in range(N) for c in range(depth)]
            neg.append(" ".join(str(-u) for u in units) + " 0\n")
            f.write(f"{i} " + " ".join("".join(map(str, col)) for col in cols) + " | " + " ".join(map(str, units)) + "\n")
    with open(os.path.join(out, "cover.cnf"), "w") as g:
        g.write(comments + f"c cover: base and the negation of all {len(cs)} cubes\np cnf {nv} {nc + len(cs)}\n" + body + "".join(neg))
    print(f"{len(cs)} cubes of depth {depth} for k={k} N={N} in {out}")


if __name__ == "__main__":
    main()
