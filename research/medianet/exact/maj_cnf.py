#!/usr/bin/env python3
"""Exact-synthesis CNF for "is there a fan-in-2 AND/OR circuit with exactly g gates computing MAJ_n?"

By the 0-1 principle, a min/max straight-line program returns the median of n values for every
input iff the same program read as an AND/OR circuit computes MAJ_n (threshold k = (n+1)/2) on
0-1 inputs. Monotonicity lets us check only the two weight slices k-1 and k: a monotone function
that agrees with MAJ_n there agrees everywhere. So the care set is C(n,k-1) + C(n,k) rows.

Encoding (separate left/right operand selectors, operand-value auxiliaries):
  l[i][a], r[i][b]  one-hot operand choice of gate i, a < b < i
  t[i]              gate type, 0 = AND (min), 1 = OR (max)
  L[i][row], R[i][row], x[i][row]   operand values and gate value on each care row

Symmetry breaking and pruning, every rule keeps at least one optimal circuit:
  * first gate is AND(x0, x1)        (input symmetry of MAJ_n plus self-duality AND<->OR)
  * no dead gates                    (a minimal circuit has none)
  * colex order of adjacent independent gates: if gate i+1 does not read gate i then
    (b_i, a_i, t_i) <lex (b_{i+1}, a_{i+1}, t_{i+1})       (Knuth 7.1.2 normal chains)
  * input order: input j is first read no later than input j+1 (inputs are interchangeable)
  * --distinct: no two nodes agree on every care row and no gate is constant on the care set
    (a minimal circuit has no such pair: replacing one by the other keeps a monotone circuit
    that is right on the slices, hence computes MAJ_n, with fewer gates)

Because rules such as --distinct exclude padded circuits, UNSAT at g-1 alone does not prove a
lower bound of g; prove_lower_bound.sh refutes every h < g separately.

Output: DIMACS on stdout (or -o FILE); a JSON side file with the variable map (-m FILE) lets
decode_circuit.py turn a model into a .mm program.
"""
import argparse, itertools, json, sys


def build(n, g, distinct=True, input_order=True, cube=None):
    assert n % 2 == 1 and n >= 3
    k = (n + 1) // 2
    rows = [r for r in itertools.product((0, 1), repeat=n) if sum(r) in (k - 1, k)]
    R = len(rows)
    nv = [0]
    clauses = []

    def new():
        nv[0] += 1
        return nv[0]

    def add(c):
        clauses.append(c)

    N = n + g
    gates = range(n, N)
    l = {i: {a: new() for a in range(i - 1)} for i in gates}      # left operand a in [0, i-2]
    r = {i: {b: new() for b in range(1, i)} for i in gates}       # right operand b in [1, i-1]
    t = {i: new() for i in gates}
    x = {i: [new() for _ in range(R)] for i in gates}
    Lv = {i: [new() for _ in range(R)] for i in gates}
    Rv = {i: [new() for _ in range(R)] for i in gates}

    def amo(vs):
        # pairwise for small groups, sequential counter otherwise
        if len(vs) <= 6:
            for a, b in itertools.combinations(vs, 2):
                add([-a, -b])
            return
        s = [new() for _ in vs[:-1]]
        add([-vs[0], s[0]])
        for j in range(1, len(vs) - 1):
            add([-vs[j], s[j]])
            add([-s[j - 1], s[j]])
            add([-vs[j], -s[j - 1]])
        add([-vs[-1], -s[-1]])

    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        add(lv); amo(lv)
        add(rv); amo(rv)
        for a, la in l[i].items():                     # a < b
            for b, rb in r[i].items():
                if b <= a:
                    add([-la, -rb])
        for row in range(R):
            for a, la in l[i].items():
                if a < n:
                    add([-la, Lv[i][row] if rows[row][a] else -Lv[i][row]])
                else:
                    add([-la, -Lv[i][row], x[a][row]]); add([-la, Lv[i][row], -x[a][row]])
            for b, rb in r[i].items():
                if b < n:
                    add([-rb, Rv[i][row] if rows[row][b] else -Rv[i][row]])
                else:
                    add([-rb, -Rv[i][row], x[b][row]]); add([-rb, Rv[i][row], -x[b][row]])
            y, p, q, ti = x[i][row], Lv[i][row], Rv[i][row], t[i]
            add([ti, -y, p]); add([ti, -y, q]); add([ti, y, -p, -q])          # AND
            add([-ti, y, -p]); add([-ti, y, -q]); add([-ti, -y, p, q])        # OR

    # first gate AND(x0, x1)
    add([l[n][0]]); add([r[n][1]]); add([-t[n]])
    # output
    for row in range(R):
        add([x[N - 1][row] if sum(rows[row]) >= k else -x[N - 1][row]])
    # no dead gates
    for i in gates:
        if i < N - 1:
            add([l[j][i] for j in gates if j > i + 1 and i in l[j]] + [r[j][i] for j in gates if j > i])
    # every input is read (implied by correctness, helps propagation)
    for a in range(n):
        add([l[j][a] for j in gates if a in l[j]] + [r[j][a] for j in gates if a in r[j]])
    # colex order of adjacent independent gates: key = (b, a, t), strictly increasing
    for i in gates:
        j = i + 1
        if j >= N:
            break
        for v, rjv in r[j].items():
            if v == i:
                continue                                   # gate j reads gate i: no constraint
            for w, riw in r[i].items():
                if w > v:
                    add([-rjv, -riw])                      # b_i <= b_j
            if v in r[i]:
                riv = r[i][v]
                for u, lju in l[j].items():
                    for w, liw in l[i].items():
                        if w > u:
                            add([-rjv, -riv, -lju, -liw])  # b equal -> a_i <= a_j
                    if u in l[i]:
                        add([-rjv, -riv, -lju, -l[i][u], -t[i]])   # same pair -> AND then OR
                        add([-rjv, -riv, -lju, -l[i][u], t[j]])
    if input_order:
        # first use of input j is no later than first use of input j+1. Valid together with
        # the colex rule and the first-gate rule: the lexicographically smallest key sequence
        # over input relabelings, topological orders and dualization satisfies all three.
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
    if distinct:
        nodes_vals = {}
        for a in range(n):
            nodes_vals[a] = [bool(rows[row][a]) for row in range(R)]
        for i in gates:
            add(list(x[i]))                                # not constant 0
            add([-v for v in x[i]])                        # not constant 1
            for a in range(i):
                if a < n:
                    # differs from input a somewhere: some row where x != input a
                    add([(-x[i][row] if nodes_vals[a][row] else x[i][row]) for row in range(R)])
                else:
                    d = [new() for _ in range(R)]
                    for row in range(R):
                        add([-d[row], x[i][row], x[a][row]])
                        add([-d[row], -x[i][row], -x[a][row]])
                    add(d)
    if cube:
        for lit in cube:
            add([lit])
    meta = {"n": n, "g": g, "rows": R, "l": {i: l[i] for i in gates}, "r": {i: r[i] for i in gates},
            "t": t, "vars": nv[0], "clauses": len(clauses)}
    return nv[0], clauses, meta


def write_dimacs(f, nvars, clauses, comment=""):
    if comment:
        f.write("c " + comment + "\n")
    f.write(f"p cnf {nvars} {len(clauses)}\n")
    f.write("".join(" ".join(map(str, c)) + " 0\n" for c in clauses))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("g", type=int)
    ap.add_argument("-o", "--out")
    ap.add_argument("-m", "--map")
    ap.add_argument("--no-distinct", action="store_true")
    ap.add_argument("--no-input-order", action="store_true")
    a = ap.parse_args()
    nvars, cls, meta = build(a.n, a.g, distinct=not a.no_distinct, input_order=not a.no_input_order)
    out = open(a.out, "w") if a.out else sys.stdout
    write_dimacs(out, nvars, cls, f"MAJ_{a.n} exact synthesis, AND/OR fan-in 2, exactly {a.g} gates, "
                 f"distinct={not a.no_distinct}, input_order={not a.no_input_order}, care rows={meta['rows']}")
    if a.map:
        json.dump(meta, open(a.map, "w"))
    print(f"MAJ_{a.n} g={a.g}: vars={nvars} clauses={len(cls)}", file=sys.stderr)
