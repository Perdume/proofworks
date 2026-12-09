#!/usr/bin/env python3
"""CNF for "is there a binary (1bar,2)-locating array with N rows and k columns?"

A (1bar,2)-LA: every 2-way interaction {(a,u),(b,w)} appears in some row (covering), and
any two distinct interactions appear in different row sets (locating). Variables x[r][c]
(true = symbol 1). The locating condition is split three ways:

  * same column pair: the four cells partition the rows, so covering already separates them;
  * one shared column with different symbols: disjoint row sets, covering separates them;
  * one shared column a with the same symbol u, other columns b<c: rho(a=u,b=w) != rho(a=u,c=z)
    iff some row has x[a]=u and (x[b] xor x[c]) == (w == z). Depends only on (a,u,b,c,w==z);
  * four distinct columns: a difference variable per row.

Symmetry breaking (all optional, default on):
  * row 0 is all zeros (column flips),
  * rows strictly increasing, columns strictly increasing (double lex; rows are distinct
    without loss of generality when N <= 2^k, columns are distinct in any LA),
  * --minside: each column has at least s zeros and s ones, where 2^s - 2 >= 2(k-1)
    (the 2(k-1) interactions {(a,u),(b,*)} are distinct non-empty proper subsets of rows(a=u)).

  * --minrow (off by default; needs lex and minside and N even): row 0 is a row whose
    normalisation (flip the columns where it has a 1) leaves the fewest columns of weight
    N/2 + 1. Any array can be put in this form: normalise at a row that minimises that
    number, then sort; sorting moves no column weight. For N = 12 this says: in every row,
    the 1s in columns of weight 5 are at least as many as the 1s in columns of weight 7
    (flipping a weight-5 column makes it weight 7 and vice versa). Only valid when every
    column weight lies in [N/2 - 1, N/2 + 1], which --minside guarantees for these (k, N);
    the encoder checks that.

usage: encode_la.py k N [-o out.cnf] [--no-lex] [--no-minside] [--minrow]
"""
import argparse
import itertools
import sys


class CNF:
    def __init__(self):
        self.nv = 0
        self.clauses = []

    def var(self):
        self.nv += 1
        return self.nv

    def add(self, *lits):
        self.clauses.append(lits)


def lex_less(cnf, A, B, strict=True):
    """A <_lex B for equal-length lists of variables (index 0 most significant)."""
    # e[i]: A[0..i) == B[0..i) ; standard chain encoding
    n = len(A)
    eq = None  # literal meaning "equal so far"; None = true
    for i in range(n):
        a, b = A[i], B[i]
        # if equal so far then a <= b  :  eq -> (!a or b)
        if eq is None:
            cnf.add(-a, b)
        else:
            cnf.add(-eq, -a, b)
        if i == n - 1:
            if strict:
                # equal so far -> not (a == b): with a<=b means a=0,b=1
                if eq is None:
                    cnf.add(-a)
                    cnf.add(b)
                else:
                    cnf.add(-eq, -a)
                    cnf.add(-eq, b)
            break
        ne = cnf.var()
        # ne <-> eq and (a == b)   (only need ne <- eq and a==b direction for soundness of forcing)
        # we need: eq and a==b -> ne
        if eq is None:
            cnf.add(a, b, ne)
            cnf.add(-a, -b, ne)
            cnf.add(-ne, -a, b)  # ne -> a==b (helps propagation)
            cnf.add(-ne, a, -b)
        else:
            cnf.add(-eq, a, b, ne)
            cnf.add(-eq, -a, -b, ne)
            cnf.add(-ne, eq)
            cnf.add(-ne, -a, b)
            cnf.add(-ne, a, -b)
        eq = ne


def atleast(cnf, lits, m):
    """sequential counter: at least m of lits true."""
    n = len(lits)
    if m <= 0:
        return
    if m > n:
        cnf.add()
        return
    # s[i][j]: among first i+1 lits, at least j+1 true (only upward implications needed: s -> ...)
    # encode "at least m" as "at most n-m of the negations"
    neg = [-l for l in lits]
    atmost(cnf, neg, n - m)


def atmost(cnf, lits, m):
    n = len(lits)
    if m >= n:
        return
    if m == 0:
        for l in lits:
            cnf.add(-l)
        return
    s = [[cnf.var() for _ in range(m)] for _ in range(n)]
    cnf.add(-lits[0], s[0][0])
    for j in range(1, m):
        cnf.add(-s[0][j])
    for i in range(1, n):
        cnf.add(-lits[i], s[i][0])
        cnf.add(-s[i - 1][0], s[i][0])
        for j in range(1, m):
            cnf.add(-lits[i], -s[i - 1][j - 1], s[i][j])
            cnf.add(-s[i - 1][j], s[i][j])
        cnf.add(-lits[i], -s[i - 1][m - 1])


def counter_outputs(cnf, lits, upto):
    """o[j] (j = 1..upto): forced true when at least j of lits are true (sequential counter, upward only)."""
    n = len(lits)
    s = [[cnf.var() for _ in range(upto)] for _ in range(n)]
    for i in range(n):
        cnf.add(-lits[i], s[i][0])
        if i > 0:
            for j in range(upto):
                cnf.add(-s[i - 1][j], s[i][j])
                if j > 0:
                    cnf.add(-lits[i], -s[i - 1][j - 1], s[i][j])
    return [None] + [s[n - 1][j] for j in range(upto)]


def encode(k, N, lex=True, minside=True, minrow=False):
    cnf = CNF()
    x = [[cnf.var() for _ in range(k)] for _ in range(N)]

    def lit(v, u):
        return v if u else -v

    pairs = list(itertools.combinations(range(k), 2))
    # y[(a,b,u,w)][r]
    y = {}
    for a, b in pairs:
        for u in (0, 1):
            for w in (0, 1):
                col = []
                for r in range(N):
                    t = cnf.var()
                    la, lb = lit(x[r][a], u), lit(x[r][b], w)
                    cnf.add(-t, la)
                    cnf.add(-t, lb)
                    cnf.add(t, -la, -lb)
                    col.append(t)
                y[(a, b, u, w)] = col
                cnf.add(*col)  # covering
    # e[(b,c)][r] <-> x[r][b] xor x[r][c]
    e = {}
    for b, c in pairs:
        col = []
        for r in range(N):
            t = cnf.var()
            p, q = x[r][b], x[r][c]
            cnf.add(-t, p, q)
            cnf.add(-t, -p, -q)
            cnf.add(t, -p, q)
            cnf.add(t, p, -q)
            col.append(t)
        e[(b, c)] = col
    # shared column, same symbol
    for a in range(k):
        others = [c for c in range(k) if c != a]
        for b, c in itertools.combinations(others, 2):
            for u in (0, 1):
                for q in (0, 1):
                    wit = []
                    for r in range(N):
                        g = cnf.var()
                        cnf.add(-g, lit(x[r][a], u))
                        cnf.add(-g, lit(e[(b, c)][r], q))
                        wit.append(g)
                    cnf.add(*wit)
    # four distinct columns
    for (a, b), (c, d) in itertools.combinations(pairs, 2):
        if len({a, b, c, d}) < 4:
            continue
        for u, w, z, v in itertools.product((0, 1), repeat=4):
            yi, yj = y[(a, b, u, w)], y[(c, d, z, v)]
            wit = []
            for r in range(N):
                h = cnf.var()
                cnf.add(-h, yi[r], yj[r])
                cnf.add(-h, -yi[r], -yj[r])
                wit.append(h)
            cnf.add(*wit)
    if lex:
        for c in range(k):
            cnf.add(-x[0][c])
        for r in range(N - 1):
            lex_less(cnf, x[r], x[r + 1], strict=True)
        for c in range(k - 1):
            lex_less(cnf, [x[r][c] for r in range(N)], [x[r][c + 1] for r in range(N)], strict=True)
    if minside:
        s = 1
        while 2 ** s - 2 < 2 * (k - 1):
            s += 1
        for c in range(k):
            colv = [x[r][c] for r in range(N)]
            atleast(cnf, colv, s)
            atleast(cnf, [-v for v in colv], s)
    if minrow:
        h = N // 2
        assert lex and minside and N % 2 == 0, "--minrow needs lex, minside and even N"
        assert s >= h - 1, "--minrow needs every column weight in [N/2-1, N/2+1]"
        lo_w, hi_w = h - 1, h + 1
        o = []
        for c in range(k):
            o.append(counter_outputs(cnf, [x[r][c] for r in range(N)], hi_w))
        for r in range(1, N):
            lits = []
            for c in range(k):
                p = cnf.var()  # row r has a 1 in column c and column c has weight <= N/2-1
                cnf.add(-p, x[r][c])
                cnf.add(-p, -o[c][h])
                q = cnf.var()  # forced when row r has a 1 in column c and column c has weight >= N/2+1
                cnf.add(q, -x[r][c], -o[c][hi_w])
                lits.append(p)
                lits.append(-q)
            atleast(cnf, lits, k)
    return cnf, x


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("k", type=int)
    ap.add_argument("N", type=int)
    ap.add_argument("-o", "--out")
    ap.add_argument("--no-lex", action="store_true")
    ap.add_argument("--no-minside", action="store_true")
    ap.add_argument("--minrow", action="store_true")
    args = ap.parse_args()
    cnf, x = encode(args.k, args.N, lex=not args.no_lex, minside=not args.no_minside, minrow=args.minrow)
    out = open(args.out, "w") if args.out else sys.stdout
    extra = " minrow=True" if args.minrow else ""
    out.write(f"c binary (1bar,2)-LA k={args.k} N={args.N} lex={not args.no_lex} minside={not args.no_minside}{extra}\n")
    out.write(f"c x[r][c] = {1} + r*{args.k} + c\n")
    out.write(f"p cnf {cnf.nv} {len(cnf.clauses)}\n")
    for cl in cnf.clauses:
        out.write(" ".join(map(str, cl)) + " 0\n")
    if args.out:
        out.close()


if __name__ == "__main__":
    main()
