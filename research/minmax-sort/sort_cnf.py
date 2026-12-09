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

usage: sort_cnf.py n g [--ranks 1,2,...] [-o OUT.cnf] [-m MAP.json]
"""
import argparse, itertools, json, sys


def build(n, g, ranks):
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
    meta = {"n": n, "g": g, "ranks": ranks, "rows": R, "l": l, "r": r, "t": t, "o": o}
    return nv[0], clauses, meta


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("g", type=int)
    ap.add_argument("--ranks", help="comma-separated k (k-th largest, 1 = max); default all")
    ap.add_argument("-o", "--out")
    ap.add_argument("-m", "--map")
    a = ap.parse_args()
    ranks = [int(k) for k in a.ranks.split(",")] if a.ranks else list(range(1, a.n + 1))
    nvars, cls, meta = build(a.n, a.g, ranks)
    out = open(a.out, "w") if a.out else sys.stdout
    out.write(f"c min/max exact synthesis n={a.n} g={a.g} ranks={ranks} rows={meta['rows']}\n")
    out.write(f"p cnf {nvars} {len(cls)}\n")
    out.write("".join(" ".join(map(str, c)) + " 0\n" for c in cls))
    if a.map:
        json.dump({k: (v if not isinstance(v, dict) else {str(kk): vv for kk, vv in v.items()})
                   for k, v in meta.items()}, open(a.map, "w"))
    print(f"n={a.n} g={a.g} ranks={ranks}: vars={nvars} clauses={len(cls)}", file=sys.stderr)
