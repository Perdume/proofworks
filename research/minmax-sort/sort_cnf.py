#!/usr/bin/env python3
"""Exact-synthesis CNF: is there a fan-in-2 min/max straight-line program with exactly g ops
whose values include every order statistic in the set K of n inputs? K = all ranks is sorting.

0-1 principle: a min/max program yields the k-th largest of n values for every ordered input iff,
read as an AND/OR circuit, it computes the threshold function THR_k (at least k ones) on every
0-1 input. All 2^n rows are kept: dropping the all-0 and all-1 rows would make THR_1 and THR_n
constant on the rows, which the `distinct` rule forbids.

Encoding follows research/medianet/exact/maj_cnf.py (separate left/right operand selectors and
operand-value auxiliaries), with one-hot output assignment o[k][i] "gate i computes THR_k".

Symmetry breaking and pruning; every rule keeps at least one optimal program because the target
set {THR_k : k in K} is closed under input permutation, and under dualization (AND<->OR maps
THR_k to THR_{n+1-k}) whenever K is closed under k -> n+1-k (true for sorting):
  * first gate is AND(x0, x1)                 (needs K self-dual; disabled otherwise)
  * no dead gates: each gate is read later or is an output
  * colex order of adjacent independent gates (Knuth 7.1.2 normal chains)
  * input order: input j is first read no later than input j+1
  * distinct: no two nodes agree on every row, no gate equals an input, no constant gate
Because `distinct` excludes padded programs, a lower bound G needs every h in [|K|, G-1]
refuted separately (h < |K| is impossible: the |K| outputs are distinct gates).

Restriction counting (--restrict TABLE, research/minmax-sort/fsearch/METHOD.md R1): for a subset J of
the target ranks and a restriction (inputs F fixed to c, o ones), the care rows are the rows of
weight k-1 and k (k in J) that agree with c. On them a min/max program for the ranks in J
restricts to one for the ranks {k-o} of n-|F| values, so at least M_{n-|F|}({k-o}) gates have a
value vector there that is not constant, not a free input and not an earlier gate's ("new").
TABLE lines are "m mask value" with proven lower bounds (mask bit k-1 = rank k); the problem
itself (F empty, J = all ranks) is never used.

usage: sort_cnf.py n g [--ranks 1,2,...] [--restrict TABLE] [--rdepth 1] [-o OUT.cnf] [-m MAP.json]
"""
import argparse, itertools, json, sys


def load_table(path):
    tab = {}
    for line in open(path):
        line = line.split("#")[0].split()
        if len(line) >= 3:
            tab[int(line[0]), int(line[1])] = max(tab.get((int(line[0]), int(line[1])), 0), int(line[2]))
    return tab


def add_restrictions(n, g, ranks, rows, x, gates, table, depth, new, add):
    R = len(rows)
    D = {}

    def diff(j, m, row):
        key = (j, m, row)
        if key not in D:
            d = new()
            add([-d, x[j][row], x[m][row]])
            add([-d, -x[j][row], -x[m][row]])
            D[key] = d
        return D[key]

    gl = list(gates)
    nsets = 0
    for f in range(0, depth + 1):
        for F in itertools.combinations(range(n), f):
            for c in itertools.product((0, 1), repeat=f):
                o, m = sum(c), n - f
                if m < 2:
                    continue
                valid = [k for k in ranks if 1 <= k - o <= m]
                for size in range(1, len(valid) + 1):
                    for J in itertools.combinations(valid, size):
                        if f == 0 and sorted(J) == sorted(ranks):
                            continue
                        s = table.get((m, sum(1 << (k - o - 1) for k in J)), 0)
                        if s <= 0:
                            continue
                        nsets += 1
                        if s > g:
                            v = new(); add([v]); add([-v]); continue
                        S = [row for row in range(R) if all(rows[row][a] == b for a, b in zip(F, c))
                             and any(sum(rows[row]) in (k - 1, k) for k in J)]
                        free = [a for a in range(n) if a not in F]
                        newv = []
                        for j in gl:
                            v = new(); newv.append(v)
                            add([-v] + [x[j][row] for row in S])
                            add([-v] + [-x[j][row] for row in S])
                            for a in free:
                                add([-v] + [(-x[j][row] if rows[row][a] else x[j][row]) for row in S])
                            for mm in gl:
                                if mm >= j:
                                    break
                                add([-v] + [diff(j, mm, row) for row in S])
                        M = g - s
                        lits = [-v for v in newv]
                        if M == 0:
                            for v in newv:
                                add([v])
                            continue
                        reg = [[new() for _ in range(M)] for _ in lits]
                        for i, lit in enumerate(lits):
                            add([-lit, reg[i][0]])
                            if i > 0:
                                for b in range(M):
                                    add([-reg[i - 1][b], reg[i][b]])
                                for b in range(1, M):
                                    add([-lit, -reg[i - 1][b - 1], reg[i][b]])
                                add([-lit, -reg[i - 1][M - 1]])
    return nsets


def build(n, g, ranks, table=None, rdepth=1):
    rows = list(itertools.product((0, 1), repeat=n))
    R = len(rows)
    selfdual = sorted(ranks) == sorted(n + 1 - k for k in ranks)
    nv = [0]
    clauses = []

    def new():
        nv[0] += 1
        return nv[0]

    def add(c):
        clauses.append(c)

    def amo(vs):
        if len(vs) <= 6:
            for a, b in itertools.combinations(vs, 2):
                add([-a, -b])
            return
        s = [new() for _ in vs[:-1]]
        add([-vs[0], s[0]])
        for j in range(1, len(vs) - 1):
            add([-vs[j], s[j]]); add([-s[j - 1], s[j]]); add([-vs[j], -s[j - 1]])
        add([-vs[-1], -s[-1]])

    N = n + g
    gates = range(n, N)
    l = {i: {a: new() for a in range(i - 1)} for i in gates}
    r = {i: {b: new() for b in range(1, i)} for i in gates}
    t = {i: new() for i in gates}
    x = {i: [new() for _ in range(R)] for i in gates}
    Lv = {i: [new() for _ in range(R)] for i in gates}
    Rv = {i: [new() for _ in range(R)] for i in gates}
    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        add(lv); amo(lv); add(rv); amo(rv)
        for a, la in l[i].items():
            for b, rb in r[i].items():
                if b <= a:
                    add([-la, -rb])
        for row in range(R):
            for sel, V in ((l[i], Lv[i]), (r[i], Rv[i])):
                for a, s in sel.items():
                    if a < n:
                        add([-s, V[row] if rows[row][a] else -V[row]])
                    else:
                        add([-s, -V[row], x[a][row]]); add([-s, V[row], -x[a][row]])
            y, p, q, ti = x[i][row], Lv[i][row], Rv[i][row], t[i]
            add([ti, -y, p]); add([ti, -y, q]); add([ti, y, -p, -q])
            add([-ti, y, -p]); add([-ti, y, -q]); add([-ti, -y, p, q])
    # outputs: one-hot gate per rank
    o = {}
    for k in ranks:
        o[k] = {i: new() for i in gates}
        vs = list(o[k].values())
        add(vs); amo(vs)
        for i, v in o[k].items():
            for row in range(R):
                add([-v, x[i][row] if sum(rows[row]) >= k else -x[i][row]])
    if selfdual:
        add([l[n][0]]); add([r[n][1]]); add([-t[n]])
    # no dead gates
    for i in gates:
        readers = [l[j][i] for j in gates if i in l[j]] + [r[j][i] for j in gates if i in r[j]]
        add(readers + [o[k][i] for k in ranks])
    for a in range(n):
        add([l[j][a] for j in gates if a in l[j]] + [r[j][a] for j in gates if a in r[j]])
    # colex order of adjacent independent gates
    for i in gates:
        j = i + 1
        if j >= N:
            break
        for v, rjv in r[j].items():
            if v == i:
                continue
            for w, riw in r[i].items():
                if w > v:
                    add([-rjv, -riw])
            if v in r[i]:
                riv = r[i][v]
                for u, lju in l[j].items():
                    for w, liw in l[i].items():
                        if w > u:
                            add([-rjv, -riv, -lju, -liw])
                    if u in l[i]:
                        add([-rjv, -riv, -lju, -l[i][u], -t[i]])
                        add([-rjv, -riv, -lju, -l[i][u], t[j]])
    # input order (first use)
    U = {}
    for j in range(n):
        prev = None
        for i in gates:
            u = new()
            here = ([l[i][j]] if j in l[i] else []) + ([r[i][j]] if j in r[i] else [])
            for h in here:
                add([-h, u])
            if prev is not None:
                add([-prev, u])
            add([-u] + here + ([prev] if prev is not None else []))
            U[j, i] = u
            prev = u
    for j in range(n - 1):
        for i in gates:
            add([-U[j + 1, i], U[j, i]])
    # distinct
    for i in gates:
        add(list(x[i])); add([-v for v in x[i]])
        for a in range(i):
            if a < n:
                add([(-x[i][row] if rows[row][a] else x[i][row]) for row in range(R)])
            else:
                d = [new() for _ in range(R)]
                for row in range(R):
                    add([-d[row], x[i][row], x[a][row]]); add([-d[row], -x[i][row], -x[a][row]])
                add(d)
    if table:
        add_restrictions(n, g, ranks, rows, x, gates, table, rdepth, new, add)
    meta = {"n": n, "g": g, "ranks": ranks, "rows": R, "l": l, "r": r, "t": t, "o": o, "x": x}
    return nv[0], clauses, meta


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("g", type=int)
    ap.add_argument("--ranks", help="comma-separated k (k-th largest, 1 = max); default all")
    ap.add_argument("--restrict", help="table of proven lower bounds 'm mask value'")
    ap.add_argument("--rdepth", type=int, default=1)
    ap.add_argument("-o", "--out")
    ap.add_argument("-m", "--map")
    a = ap.parse_args()
    ranks = [int(k) for k in a.ranks.split(",")] if a.ranks else list(range(1, a.n + 1))
    nvars, cls, meta = build(a.n, a.g, ranks, load_table(a.restrict) if a.restrict else None, a.rdepth)
    out = open(a.out, "w") if a.out else sys.stdout
    out.write(f"c min/max exact synthesis n={a.n} g={a.g} ranks={ranks} rows={meta['rows']}\n")
    out.write(f"p cnf {nvars} {len(cls)}\n")
    out.write("".join(" ".join(map(str, c)) + " 0\n" for c in cls))
    if a.map:
        json.dump({k: (v if not isinstance(v, dict) else {str(kk): vv for kk, vv in v.items()})
                   for k, v in meta.items()}, open(a.map, "w"))
    print(f"n={a.n} g={a.g} ranks={ranks}: vars={nvars} clauses={len(cls)}", file=sys.stderr)
