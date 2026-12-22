#!/usr/bin/env python3
"""CNF for "M(n) = M_n({2..n-1}) + 2" (OP-14), independent of msearch3: a circuit with G gates for THR_2, ...,
THR_{n-1} of n inputs (sort_cnf.py with those ranks: its symmetry breaking and restriction counting) whose
signals (inputs and gates) contain at most two whose OR is THR_1 and at most two whose AND is THR_n.

For n = 5, G = 15 this is the question whether M(5) = 17 (fsearch/METHOD.md P2, paper Proposition 3.6): in a
17-gate sorting circuit no gate reads the gates computing THR_1 and THR_5, THR_1 is an OR and THR_5 an AND, so
deleting them leaves a 15-gate circuit for {2,3,4}. That circuit is optimal (M_5({2,3,4}) >= 15,
certs/SORT5_lb17.cert), so the rules of sort_cnf.py keep one such circuit (each rule keeps an optimal circuit
up to input permutation, dualization and gate order), and the two extra conditions depend only on the set of
signal functions, which input permutations and gate orders keep and dualization maps to itself (it swaps
the two conditions). Hence UNSAT for n = 5, G = 15 means M(5) >= 18.

Signals are monotone and not constant (inputs, and gates by the `distinct` rule), so OR(P) = THR_1 iff every
row of weight 1 has a signal in P equal to 1 there, and AND(Q) = THR_n iff every row of weight n-1 has a
signal in Q equal to 0 there.

usage: split_cnf.py N G TABLE OUT.cnf [--rdepth D] [--map MAP.json]
       split_cnf.py --decode MAP.json SOLVER_OUTPUT     (prints the circuit of a model and checks it)
TABLE: restriction rows "m mask value" (proven lower bounds), as for sort_cnf.py --restrict."""
import argparse, itertools, json, sys


def build_split(n, g, table, rdepth):
    from sort_cnf import build, load_table
    nv, cls, meta = build(n, g, list(range(2, n)), load_table(table), rdepth)
    x = meta["x"]
    rows = list(itertools.product((0, 1), repeat=n))
    top = [nv]

    def new():
        top[0] += 1
        return top[0]

    chosen = []

    def cover(rset, want):
        """1..2 chosen signals; on every row of rset some chosen signal has value `want`."""
        p = {j: new() for j in range(n + g)}
        chosen.append(p)
        ps = list(p.values())
        cls.append(ps)
        for a, b, c in itertools.combinations(ps, 3):
            cls.append([-a, -b, -c])
        for r in rset:
            lits = []
            for j in range(n + g):
                if j < n:
                    if rows[r][j] == want:
                        lits.append(p[j])
                    continue
                v = x[j][r] if want else -x[j][r]
                c = new()
                cls.append([-c, p[j]]); cls.append([-c, v])
                lits.append(c)
            cls.append(lits)

    cover([r for r in range(len(rows)) if sum(rows[r]) == 1], 1)       # OR of the chosen signals = THR_1
    cover([r for r in range(len(rows)) if sum(rows[r]) == n - 1], 0)   # AND of the chosen signals = THR_n
    mp = {"n": n, "g": g, "l": {str(i): {str(a): v for a, v in d.items()} for i, d in meta["l"].items()},
          "r": {str(i): {str(a): v for a, v in d.items()} for i, d in meta["r"].items()},
          "t": {str(i): v for i, v in meta["t"].items()},
          "or": {str(j): v for j, v in chosen[0].items()}, "and": {str(j): v for j, v in chosen[1].items()}}
    return top[0], cls, mp


def decode(mapfile, outfile):
    m = json.load(open(mapfile))
    model = set()
    for line in open(outfile):
        if line.startswith("v"):
            model |= {int(t) for t in line.split()[1:] if int(t) > 0}
    n, g = m["n"], m["g"]
    rows = list(itertools.product((0, 1), repeat=n))
    val = {j: [r[j] for r in rows] for j in range(n)}
    for i in range(n, n + g):
        a = [int(k) for k, v in m["l"][str(i)].items() if v in model]
        b = [int(k) for k, v in m["r"][str(i)].items() if v in model]
        assert len(a) == 1 and len(b) == 1, f"gate {i}: operands {a} {b}"
        isand = m["t"][str(i)] not in model          # sort_cnf.py: t true = OR, t false = AND
        val[i] = [(p & q) if isand else (p | q) for p, q in zip(val[a[0]], val[b[0]])]
        print(f"g{i} = {'AND' if isand else 'OR'}({a[0]}, {b[0]})")
    thr = {k: [int(sum(r) >= k) for r in rows] for k in range(1, n + 1)}
    sig = [val[j] for j in range(n + g)]
    ok = all(any(s == thr[k] for s in sig) for k in range(2, n))
    P = [int(j) for j, v in m["or"].items() if v in model]
    Q = [int(j) for j, v in m["and"].items() if v in model]
    ok &= 1 <= len(P) <= 2 and 1 <= len(Q) <= 2
    ok &= [max(sig[j][r] for j in P) for r in range(len(rows))] == thr[1]
    ok &= [min(sig[j][r] for j in Q) for r in range(len(rows))] == thr[n]
    print(f"OR of signals {P} = THR_1, AND of signals {Q} = THR_{n}: {'circuit OK' if ok else 'CHECK FAILED'}")
    return ok


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--decode":
        sys.exit(0 if decode(sys.argv[2], sys.argv[3]) else 1)
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int); ap.add_argument("g", type=int); ap.add_argument("table"); ap.add_argument("out")
    ap.add_argument("--rdepth", type=int, default=1); ap.add_argument("--map")
    a = ap.parse_args()
    nv, cls, mp = build_split(a.n, a.g, a.table, a.rdepth)
    with open(a.out, "w") as f:
        f.write(f"c split: n={a.n} g={a.g} ranks 2..{a.n - 1} + OR->THR_1 + AND->THR_{a.n}; rdepth {a.rdepth}\n")
        f.write(f"p cnf {nv} {len(cls)}\n")
        f.write("".join(" ".join(map(str, c)) + " 0\n" for c in cls))
    print(f"vars={nv} clauses={len(cls)}", file=sys.stderr)
    if a.map:
        json.dump(mp, open(a.map, "w"))
