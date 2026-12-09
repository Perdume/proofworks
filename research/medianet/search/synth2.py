"""synth2: window synthesis with the pruning rules of exact/maj_cnf.py (OP-08).

Same question as resynth.synth (an AND/OR circuit over m window inputs whose n_out outputs
take, on each input pattern p, one of the combinations in allowed[p]), with two rules that
every minimum circuit satisfies, so each call refutes "exactly g gates" much faster:
  * no dead gates: every gate is read by a later gate or is an output;
  * distinct values: no gate equals a window input or an earlier gate on every pattern, and
    no gate is constant on every pattern (replacing one node by the other, or by the
    constant's operand, keeps every output value on every pattern and drops a gate).
With these rules "exactly g" is not monotone in g, so synth_min tries g = 1, 2, ... upward
and returns the first circuit found (the smallest, when no call runs out of budget).
"""
import itertools
from pysat.solvers import Cadical153


def synth_exact(patterns, allowed, n_out, m, g, budget=200000, rng=None, dump=None):
    """One SAT call for exactly g gates. dump=PATH: write the CNF in DIMACS and return None."""
    P = len(patterns)
    top = [0]

    def new():
        top[0] += 1
        return top[0]

    cl = []
    N = m + g
    gates = range(m, N)
    l = {i: {a: new() for a in range(i - 1)} for i in gates}
    r = {i: {b: new() for b in range(1, i)} for i in gates}
    t = {i: new() for i in gates}
    x = {i: [new() for _ in range(P)] for i in gates}

    def val(node, p):
        return bool(patterns[p][node]) if node < m else x[node][p]

    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        cl.append(lv); cl.append(rv)
        for a_, b_ in itertools.combinations(lv, 2):
            cl.append([-a_, -b_])
        for a_, b_ in itertools.combinations(rv, 2):
            cl.append([-a_, -b_])
        for a, la in l[i].items():
            for b, rb in r[i].items():
                if b <= a:
                    cl.append([-la, -rb])
        for p in range(P):
            Lv, Rv = new(), new()
            for a, la in l[i].items():
                v = val(a, p)
                if isinstance(v, bool):
                    cl.append([-la, Lv if v else -Lv])
                else:
                    cl.append([-la, -Lv, v]); cl.append([-la, Lv, -v])
            for b, rb in r[i].items():
                v = val(b, p)
                if isinstance(v, bool):
                    cl.append([-rb, Rv if v else -Rv])
                else:
                    cl.append([-rb, -Rv, v]); cl.append([-rb, Rv, -v])
            y, ti = x[i][p], t[i]
            cl += [[ti, -y, Lv], [ti, -y, Rv], [ti, y, -Lv, -Rv], [-ti, y, -Lv], [-ti, y, -Rv], [-ti, -y, Lv, Rv]]
        if i + 1 < N:   # colex order of adjacent independent gates
            j = i + 1
            for v, rjv in r[j].items():
                if v == i:
                    continue
                for w, riw in r[i].items():
                    if w > v:
                        cl.append([-rjv, -riw])
    osel, Y = [], []
    for j in range(n_out):
        cands = {node: new() for node in range(N)}
        cl.append(list(cands.values()))
        y = [new() for _ in range(P)]
        for node, sv in cands.items():
            for p in range(P):
                v = val(node, p)
                if isinstance(v, bool):
                    cl.append([-sv, y[p] if v else -y[p]])
                else:
                    cl.append([-sv, -y[p], v]); cl.append([-sv, y[p], -v])
        osel.append(cands)
        Y.append(y)
    for p in range(P):
        for c in range(1 << n_out):
            cc = tuple((c >> j) & 1 for j in range(n_out))
            if cc not in allowed[p]:
                cl.append([(-Y[j][p] if cc[j] else Y[j][p]) for j in range(n_out)])
    # no dead gates
    for i in gates:
        readers = [l[j][i] for j in gates if j > i + 1 and i in l[j]] + [r[j][i] for j in gates if j > i]
        cl.append(readers + [osel[j][i] for j in range(n_out)])
    # distinct values on the patterns (only when there are patterns to differ on)
    if P:
        for i in gates:
            # not constant
            cl.append(list(x[i]))
            cl.append([-v for v in x[i]])
            for a in range(i):
                ds = []
                for p in range(P):
                    va = val(a, p)
                    if isinstance(va, bool):
                        ds.append(-x[i][p] if va else x[i][p])
                    else:
                        d = new()
                        cl.append([-d, x[i][p], va]); cl.append([-d, -x[i][p], -va])
                        ds.append(d)
                cl.append(ds)
    if dump:
        with open(dump, "w") as f:
            f.write(f"c synth2 exact g={g} m={m} outputs={n_out} patterns={P}\np cnf {top[0]} {len(cl)}\n")
            for c in cl:
                f.write(" ".join(map(str, c)) + " 0\n")
        return None
    with Cadical153(bootstrap_with=cl) as S:
        if rng is not None:
            S.set_phases([v if rng.random() < 0.5 else -v for v in range(1, top[0] + 1)])
        S.conf_budget(budget)
        res = S.solve_limited()
        if not res:
            return None if res is False else "budget"
        model = set(v for v in S.get_model() if v > 0)
    ops = []
    for i in gates:
        a = [k for k, v in l[i].items() if v in model][0]
        b = [k for k, v in r[i].items() if v in model][0]
        ops.append(("max" if t[i] in model else "min", a, b))
    outs = [[k for k, v in c.items() if v in model][0] for c in osel]
    return ops, outs


def synth_min(patterns, allowed, n_out, m, gmax, budget=200000):
    """Smallest circuit with at most gmax gates (g = 0 means outputs are window inputs or
    constants are not allowed: g starts at 1). Returns (ops, outs) or None."""
    # g = 0: every output equals some input on all patterns
    for g in range(1, gmax + 1):
        res = synth_exact(patterns, allowed, n_out, m, g, budget)
        if res == "budget":
            return None
        if res is not None:
            return res
    return None
