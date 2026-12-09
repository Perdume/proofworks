#!/usr/bin/env python3
"""CNF for "a sequence covering array SCA(N; t, v) exists".

Rows are permutations of v events. Row r is encoded by pair-order variables
x[r][a][b] (a < b): true when a comes before b in row r. Transitivity clauses
(no 3-cycles) make every row a linear order. An ordered t-tuple (e1, ..., et)
is covered by row r when e1 < e2 < ... < et in that row; a selector
y[r][tuple] implies the t-1 consecutive pair orders, and every tuple needs one
selector.

Symmetry breaking (sound for any N, t, v):
  * row 0 is the identity 0, 1, ..., v-1 (relabel the events),
  * rows 1..N-1 are strictly increasing in lex order of their pair vectors
    (rows of a minimum array are distinct; ties would also be allowed by the
    non-strict variant, --lex le).
Every orbit of the group S_N (rows) x S_v (events) has a representative that
meets both rules, so UNSAT here means UNSAT for the unrestricted problem.

Optional redundant constraints (implied by coverage, may help the solver):
  --card K   every ordered pair (a, b) precedes in at least K rows (K = t for
             t = 3 is implied: the 3 orders a..b of {a, b, c} need 3 rows).

Cubes: --cube FILE reads lines "a 1 -2 3 0" (DIMACS cube literals) and is
only reported; use the solver's assumptions or append unit clauses with
--units "1 -2 3".

Usage:
  sca_cnf.py N V [--t 3] [--card K] [--lex lt|le] [--units "..."] -o out.cnf
Writes out.cnf and out.cnf.map (JSON: N, v, t, var ids of x).
"""
import argparse
import itertools
import json
import sys


class Enc:
    def __init__(self):
        self.nv = 0
        self.clauses = []

    def new(self):
        self.nv += 1
        return self.nv

    def add(self, c):
        self.clauses.append(c)


def build(N, v, t=3, card=0, lex="lt", lexdir="asc", balanced=False,
          tight=None, tight_first=False):
    e = Enc()
    pairs = [(a, b) for a in range(v) for b in range(a + 1, v)]
    TRUE = None
    x = {}  # (r, a, b) -> var (a<b); row 0 constant true
    for r in range(1, N):
        for (a, b) in pairs:
            x[(r, a, b)] = e.new()

    def before(r, a, b):
        """literal 'a before b in row r'; None means constant true/false
        encoded as ('T',) / ('F',)."""
        if r == 0:
            return "T" if a < b else "F"
        if a < b:
            return x[(r, a, b)]
        return -x[(r, b, a)]

    # transitivity: no 3-cycles in rows 1..N-1
    for r in range(1, N):
        for a, b, c in itertools.combinations(range(v), 3):
            xab, xbc, xac = x[(r, a, b)], x[(r, b, c)], x[(r, a, c)]
            e.add([-xab, -xbc, xac])
            e.add([xab, xbc, -xac])

    # coverage of every ordered t-tuple
    nsel = 0
    for tup in itertools.permutations(range(v), t):
        if all(tup[i] < tup[i + 1] for i in range(t - 1)):
            continue  # covered by row 0
        clause = []
        for r in range(1, N):
            y = e.new()
            nsel += 1
            for i in range(t - 1):
                lit = before(r, tup[i], tup[i + 1])
                e.add([-y, lit])
            clause.append(y)
        e.add(clause)

    # lex order of rows 1..N-1 on the pair vectors
    def lex_le(A, B, strict):
        # A <=_lex B (asc) ; A, B lists of literals
        eq_prev = None  # None == constant true
        for i, (ai, bi) in enumerate(zip(A, B)):
            pre = [] if eq_prev is None else [-eq_prev]
            e.add(pre + [-ai, bi])  # under equal prefix: ai <= bi
            eq = e.new()
            e.add(pre + [-ai, -bi, eq])
            e.add(pre + [ai, bi, eq])
            # make eq definitional (eq -> prefix equal)
            if eq_prev is not None:
                e.add([-eq, eq_prev])
            e.add([-eq, -ai, bi])
            e.add([-eq, ai, -bi])
            eq_prev = eq
        if strict:
            e.add([-eq_prev])

    for r in range(1, N - 1):
        if lex == "none":
            break  # no row order (large-neighbourhood search fixes rows)
        if tight is not None and tight_first and r <= t - 1:
            continue  # case B canonical form: only the majority rows
            #           t..N-1 are lex sorted; the minority rows 1..t-1
            #           are told apart by the region cubes (case_b_cubes.py)
        A = [x[(r, a, b)] for (a, b) in pairs]
        B = [x[(r + 1, a, b)] for (a, b) in pairs]
        if lexdir == "desc":
            A, B = B, A
        lex_le(A, B, lex == "lt")

    # cardinality: each ordered pair precedes in >= card rows
    if card:
        for (a, b) in pairs:
            for sign in (1, -1):
                lits = [sign * x[(r, a, b)] for r in range(1, N)]
                # row 0 contributes 1 when sign == 1 (a before b)
                need = card - (1 if sign == 1 else 0)
                at_least(e, lits, need)

    # case split on pair splits (t = 3, N = 9 analysis in RESULTS.md):
    #   balanced: every pair has a before b in 4 or 5 of the N rows
    #   tight (i, j): i before j in exactly t rows (row 0 is one of them)
    if balanced:
        lo, hi = 4, N - 4
        for (a, b) in pairs:
            lits = [x[(r, a, b)] for r in range(1, N)]
            at_least(e, lits, lo - 1)
            at_most(e, lits, hi - 1)
    if tight is not None:
        i, j = tight
        lits = [x[(r, i, j)] for r in range(1, N)]
        if tight_first:
            for r in range(1, N):
                e.add([x[(r, i, j)] if r < t else -x[(r, i, j)]])
        else:
            at_least(e, lits, t - 1)
            at_most(e, lits, t - 1)

    xmap = {f"{r},{a},{b}": var for (r, a, b), var in x.items()}
    return e, {"N": N, "v": v, "t": t, "x": xmap, "nsel": nsel}


def at_least(e, lits, k):
    """sequential counter: at least k of lits true."""
    n = len(lits)
    if k <= 0:
        return
    if k > n:
        e.add([])
        return
    # at least k true  <=>  at most n-k false
    neg = [-l for l in lits]
    at_most(e, neg, n - k)


def at_most(e, lits, k):
    n = len(lits)
    if k >= n:
        return
    if k == 0:
        for l in lits:
            e.add([-l])
        return
    # Sinz sequential counter
    s = [[e.new() for _ in range(k)] for _ in range(n)]
    e.add([-lits[0], s[0][0]])
    for j in range(1, k):
        e.add([-s[0][j]])
    for i in range(1, n):
        e.add([-lits[i], s[i][0]])
        e.add([-s[i - 1][0], s[i][0]])
        for j in range(1, k):
            e.add([-lits[i], -s[i - 1][j - 1], s[i][j]])
            e.add([-s[i - 1][j], s[i][j]])
        e.add([-lits[i], -s[i - 1][k - 1]])


def write(e, path, extra_units=()):
    with open(path, "w") as f:
        f.write(f"p cnf {e.nv} {len(e.clauses) + len(extra_units)}\n")
        for c in e.clauses:
            f.write(" ".join(map(str, c)) + " 0\n")
        for u in extra_units:
            f.write(f"{u} 0\n")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("N", type=int)
    ap.add_argument("v", type=int)
    ap.add_argument("--t", type=int, default=3)
    ap.add_argument("--card", type=int, default=0)
    ap.add_argument("--lex", choices=["lt", "le", "none"], default="lt")
    ap.add_argument("--lexdir", choices=["asc", "desc"], default="asc")
    ap.add_argument("--units", default="", help="extra unit literals")
    ap.add_argument("--balanced", action="store_true",
                    help="every pair splits 4/5 (case A)")
    ap.add_argument("--tight", nargs=2, type=int, metavar=("I", "J"),
                    help="I before J in exactly t rows incl. row 0 (case B)")
    ap.add_argument("--tight-first", action="store_true",
                    help="with --tight: the minority rows are rows 1..t-1")
    ap.add_argument("-o", "--out", required=True)
    a = ap.parse_args()
    e, meta = build(a.N, a.v, a.t, a.card, a.lex, a.lexdir, a.balanced,
                    tuple(a.tight) if a.tight else None, a.tight_first)
    units = [int(u) for u in a.units.split()]
    write(e, a.out, units)
    with open(a.out + ".map", "w") as f:
        json.dump(meta, f)
    print(f"{a.out}: vars={e.nv} clauses={len(e.clauses) + len(units)} "
          f"selectors={meta['nsel']}", file=sys.stderr)


if __name__ == "__main__":
    main()
