#!/usr/bin/env python3
"""cegis: counterexample-guided exact synthesis of AND/OR circuits for MAJ_n (OP-08).

Same question as maj_cnf.py ("is there a circuit with exactly g gates computing MAJ_n?"),
asked incrementally: the solver starts with a few care rows, proposes a circuit, the circuit
is evaluated on every care row (weights k-1 and k), a row it gets wrong is added, and the
solver continues with its learnt clauses (CaDiCaL through pysat, incremental).

  SAT  -> the proposed circuit is right on every care row: a g-gate median program.
  UNSAT on a subset of rows -> UNSAT on all rows (more rows only add constraints), so
          no circuit of exactly g gates satisfies the structural rules below.

Structural rules (each keeps at least one circuit of every function class it is applied to;
they use only the symmetry of MAJ_n, so they stay valid on a subset of rows: a circuit for
MAJ_n that breaks a rule can be relabelled into one that keeps it and is still right on
every row of the subset):
  * first gate is AND(x0, x1)            (input symmetry + self-duality of MAJ_n)
  * no dead gates; every input is read
  * colex order of adjacent independent gates (Knuth 7.1.2 normal chains)
  * first use of input j no later than first use of input j+1
No --distinct rule (it needs every row), so the UNSAT answer is "no circuit of exactly g
gates without dead gates", as in maj_cnf.py without --distinct.

usage: cegis.py N G [--seed S] [--init R] [--time T] [--out FILE.mm] [--solver cadical195]
"""
import argparse, itertools, os, random, sys, time
from pysat.solvers import Solver

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("g", type=int)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--init", type=int, default=16, help="random care rows to start with")
    ap.add_argument("--time", type=float, default=3600)
    ap.add_argument("--out", default=None)
    ap.add_argument("--solver", default="cadical195")
    ap.add_argument("--no-input-order", action="store_true")
    a = ap.parse_args()
    n, g = a.n, a.g
    k = (n + 1) // 2
    rng = random.Random(a.seed)
    rows = [r for r in itertools.product((0, 1), repeat=n) if sum(r) in (k - 1, k)]
    nv = [0]

    def new():
        nv[0] += 1
        return nv[0]

    S = Solver(name=a.solver)
    add = S.add_clause
    N = n + g
    gates = range(n, N)
    l = {i: {x: new() for x in range(i - 1)} for i in gates}
    r = {i: {y: new() for y in range(1, i)} for i in gates}
    t = {i: new() for i in gates}

    def amo(vs):
        if len(vs) <= 6:
            for p, q in itertools.combinations(vs, 2):
                add([-p, -q])
            return
        s = [new() for _ in vs[:-1]]
        add([-vs[0], s[0]])
        for j in range(1, len(vs) - 1):
            add([-vs[j], s[j]]); add([-s[j - 1], s[j]]); add([-vs[j], -s[j - 1]])
        add([-vs[-1], -s[-1]])

    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        add(lv); amo(lv); add(rv); amo(rv)
        for x, lx in l[i].items():
            for y, ry in r[i].items():
                if y <= x:
                    add([-lx, -ry])
    add([l[n][0]]); add([r[n][1]]); add([-t[n]])            # first gate AND(x0, x1)
    for i in gates:                                          # no dead gates
        if i < N - 1:
            add([l[j][i] for j in gates if j > i + 1 and i in l[j]] + [r[j][i] for j in gates if j > i])
    for x in range(n):                                       # every input is read
        add([l[j][x] for j in gates if x in l[j]] + [r[j][x] for j in gates if x in r[j]])
    for i in gates:                                          # colex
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
    if not a.no_input_order:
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

    def add_row(row):
        x = {i: new() for i in gates}
        for i in gates:
            Lv, Rv = new(), new()
            for p, lp in l[i].items():
                if p < n:
                    add([-lp, Lv if row[p] else -Lv])
                else:
                    add([-lp, -Lv, x[p]]); add([-lp, Lv, -x[p]])
            for q, rq in r[i].items():
                if q < n:
                    add([-rq, Rv if row[q] else -Rv])
                else:
                    add([-rq, -Rv, x[q]]); add([-rq, Rv, -x[q]])
            y, ti = x[i], t[i]
            add([ti, -y, Lv]); add([ti, -y, Rv]); add([ti, y, -Lv, -Rv])
            add([-ti, y, -Lv]); add([-ti, y, -Rv]); add([-ti, -y, Lv, Rv])
        add([x[N - 1] if sum(row) >= k else -x[N - 1]])

    def decode(model):
        ms = set(v for v in model if v > 0)
        ops = []
        for i in gates:
            x = [p for p, v in l[i].items() if v in ms][0]
            y = [q for q, v in r[i].items() if v in ms][0]
            ops.append((1 if t[i] in ms else 0, x, y))
        return ops

    def wrong_rows(ops):
        bad = []
        for row in rows:
            val = list(row)
            for kind, x, y in ops:
                val.append(val[x] | val[y] if kind else val[x] & val[y])
            if val[-1] != (sum(row) >= k):
                bad.append(row)
        return bad

    used = set()
    for row in rng.sample(rows, min(a.init, len(rows))):
        add_row(row); used.add(row)
    t0 = time.time()
    it = 0
    print(f"cegis MAJ_{n} g={g}: {len(rows)} care rows, start with {len(used)}, solver {a.solver}, "
          f"seed {a.seed}", flush=True)
    while True:
        left = a.time - (time.time() - t0)
        if left <= 0:
            print(f"TIMEOUT after {time.time() - t0:.0f}s, {it} iterations, {len(used)} rows", flush=True)
            return 2
        res = S.solve()      # one call is not time-limited: run under `timeout` for a hard limit
        it += 1
        if res is False:
            print(f"UNSAT after {time.time() - t0:.0f}s, {it} iterations, {len(used)} rows "
                  f"(no circuit of exactly {g} gates under the rules)", flush=True)
            return 1
        ops = decode(S.get_model())
        bad = wrong_rows(ops)
        if not bad:
            print(f"SAT after {time.time() - t0:.0f}s, {it} iterations, {len(used)} rows", flush=True)
            for i, (kind, x, y) in enumerate(ops):
                print(f"  g{n + i} = {'OR' if kind else 'AND'}({x}, {y})")
            if a.out:
                from mmlib import Prog
                instrs = [(x, y, None, n + i) if kind else (x, y, n + i, None) for i, (kind, x, y) in enumerate(ops)]
                p = Prog(n, instrs, [N - 1], f"median{n}-cegis", None, "median",
                         [f"cegis.py {n} {g} --seed {a.seed}: exact synthesis, {g} AND/OR gates"])
                assert p.verify()
                open(a.out, "w").write(p.to_text())
            return 0
        # add a few wrong rows (random) per iteration
        for row in rng.sample(bad, min(4, len(bad))):
            if row not in used:
                add_row(row); used.add(row)
        if it % 10 == 0:
            print(f"  [{time.time() - t0:6.0f}s] iteration {it}: {len(used)} rows, last circuit wrong on "
                  f"{len(bad)}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
