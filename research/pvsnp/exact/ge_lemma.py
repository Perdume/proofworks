#!/usr/bin/env python3
"""Executable check of the gate-elimination lemma behind --ge (GATE_ELIM.md).

For a circuit C computing f and a substitution x = c, let R be the gates that
are, on the subcube x = c, constant or equal to an earlier wire or to its
negation (rule 2). The lemma: there is a circuit for f|x=c with |C| - |R|
gates. This script *builds* that circuit for every stored circuit and for
random circuits, evaluates it, and checks

  1. the built circuit computes f|x=c exactly, with |C| - |R| gates;
  2. rule 1's removed set (readers of x, consumers of readers that turn
     constant) is contained in rule 2's;
  3. for stored n = 5 circuits: |C| - |R| >= the certified size of f|x=c
     (results/sym4.jsonl), i.e. the SAT budget never cuts off these circuits.

    python3 ge_lemma.py            # stored circuits + 20000 random circuits
"""
import glob
import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from enc import evaluate, symmetric  # noqa: E402
from table import canon, certified_sizes  # noqa: E402


def wire_vectors(n, gates, x, c):
    """Truth vector (tuple over the subcube rows) of every wire."""
    rows = [r for r in range(1 << n) if (r >> x) & 1 == c]
    vec = []
    for i in range(n):
        vec.append(tuple((r >> i) & 1 for r in rows))
    for (j, k, tab) in gates:
        vec.append(tuple((tab >> (2 * a + b)) & 1 for a, b in zip(vec[j], vec[k])))
    return rows, vec


BREAK = False   # must-fail control: also "remove" one gate that does not qualify


def removed_rule2(n, gates, x, c):
    _, vec = wire_vectors(n, gates, x, c)
    R = {}
    for g in range(len(gates)):
        w = n + g
        v = vec[w]
        if len(set(v)) == 1:
            R[g] = ("const", v[0])
            continue
        for u in range(w):
            if u == x:
                continue
            if vec[u] == v:
                R[g] = ("wire", u, 0)
                break
            if all(a != b for a, b in zip(vec[u], v)):
                R[g] = ("wire", u, 1)
                break
    if BREAK:
        bad = [g for g in range(len(gates)) if g not in R]
        if bad:
            R[bad[-1]] = ("const", 0)
    return R, vec


def removed_rule1(n, gates, x, c):
    """GATE_ELIM.md rule 1, computed from the circuit."""
    _, vec = wire_vectors(n, gates, x, c)
    d, kc = set(), set()
    for g, (j, k, _) in enumerate(gates):
        if x in (j, k):
            d.add(g)
            if len(set(vec[n + g])) == 1:
                kc.add(g)
    for g, (j, k, _) in enumerate(gates):
        if any(w >= n and (w - n) in kc for w in (j, k)):
            d.add(g)
    return d


def restrict(n, gates, x, c):
    """Build the circuit for f|x=c of the lemma. Returns (new_gates, out) where
    out is ("const", b) or ("wire", w, neg) over the n-1 remaining inputs."""
    R, _ = removed_rule2(n, gates, x, c)
    keep_inputs = [i for i in range(n) if i != x]
    newidx = {i: p for p, i in enumerate(keep_inputs)}
    rho = {x: ("const", c)}
    for i in keep_inputs:
        rho[i] = ("wire", newidx[i], 0)
    new_gates = []
    for g, (j, k, tab) in enumerate(gates):
        w = n + g
        if g in R:
            r = R[g]
            if r[0] == "const":
                rho[w] = r
            else:
                base = rho[r[1]]
                rho[w] = ("const", base[1] ^ r[2]) if base[0] == "const" else ("wire", base[1], base[2] ^ r[2])
            continue
        a_, b_ = rho[j], rho[k]
        ws = sorted({t[1] for t in (a_, b_) if t[0] == "wire"})
        while len(ws) < 2:      # pad with any other wire; the table ignores it
            ws.append(next(i for i in range(len(keep_inputs) + len(new_gates)) if i not in ws))
        p, q = ws[0], ws[1]

        def val(t, al, be):
            if t[0] == "const":
                return t[1]
            return (al if t[1] == p else be) ^ t[2]
        nt = 0
        for al in (0, 1):
            for be in (0, 1):
                bit = (tab >> (2 * val(a_, al, be) + val(b_, al, be))) & 1
                nt |= bit << (2 * al + be)
        new_gates.append((p, q, nt))
        rho[w] = ("wire", len(keep_inputs) + len(new_gates) - 1, 0)
    return new_gates, rho[n + len(gates) - 1], len(R)


def check_one(n, gates, neg_out, f):
    errs = []
    for x in range(n):
        for c in (0, 1):
            rows = [r for r in range(1 << n) if (r >> x) & 1 == c]
            want = [f[r] for r in rows]
            ng, out, nr = restrict(n, gates, x, c)
            if len(ng) != len(gates) - nr:
                errs.append(f"x={x} c={c}: size {len(ng)} != {len(gates)} - {nr}")
            m = n - 1
            got = []
            for rr in range(1 << m):
                val = [(rr >> i) & 1 for i in range(m)]
                for (j, k, tab) in ng:
                    val.append((tab >> (2 * val[j] + val[k])) & 1)
                o = out[1] if out[0] == "const" else val[out[1]] ^ out[2]
                got.append(o ^ neg_out)
            # rows of the subcube in the same order as rr: drop bit x
            order = []
            for r in rows:
                rr = (r & ((1 << x) - 1)) | ((r >> (x + 1)) << x)
                order.append(rr)
            if [got[rr] for rr in order] != want:
                errs.append(f"x={x} c={c}: restricted circuit wrong")
            R, _ = removed_rule2(n, gates, x, c)
            d1 = removed_rule1(n, gates, x, c)
            if not d1 <= set(R):
                errs.append(f"x={x} c={c}: rule 1 set {sorted(d1)} not in rule 2 set {sorted(R)}")
    return errs


def main():
    nerr = 0
    sizes4 = certified_sizes(4)
    stored = 0
    tight = []
    for path in sorted(glob.glob(os.path.join(HERE, "results", "sym*.jsonl"))):
        if path.endswith(".cubes.jsonl"):
            continue
        for line in open(path):
            r = json.loads(line)
            if "circuit" not in r:
                continue
            n, prof = r["n"], r["profile"]
            f = symmetric(n, prof)
            gates = [tuple(g) for g in r["circuit"]]
            errs = check_one(n, gates, f[0], f)
            stored += 1
            if n == 5:
                q = {0: prof[:-1], 1: prof[1:]}
                for c in (0, 1):
                    C = 0 if len(set(q[c])) == 1 else sizes4.get(canon(q[c]))
                    for x in range(n):
                        R, _ = removed_rule2(n, gates, x, c)
                        if C is not None:
                            if len(gates) - len(R) < C:
                                errs.append(f"{prof} x={x} c={c}: {len(gates)}-{len(R)} < {C}")
                            elif len(gates) - len(R) == C:
                                tight.append((prof, x, c))
            for e in errs:
                print("FAIL", prof, r["s"], e)
            nerr += len(errs)
    print(f"stored circuits checked: {stored}; budget-tight substitutions: {len(tight)}")
    rnd = random.Random(7)
    nrand = 20000
    for _ in range(nrand):
        n = rnd.choice((3, 4, 5))
        s = rnd.randint(1, 12)
        gates = []
        for g in range(s):
            w = n + g
            j, k = sorted(rnd.sample(range(w), 2))
            gates.append((j, k, rnd.randrange(16)))
        f = evaluate(n, gates, 0)
        errs = check_one(n, gates, 0, f)
        for e in errs:
            print("FAIL random", n, gates, e)
        nerr += len(errs)
    print(f"random circuits checked: {nrand}")
    # must-fail control: a wrong removal rule must be caught on these circuits
    global BREAK
    BREAK = True
    caught = 0
    for _ in range(500):
        n = rnd.choice((4, 5))
        s = rnd.randint(4, 12)
        gates = []
        for g in range(s):
            j, k = sorted(rnd.sample(range(n + g), 2))
            gates.append((j, k, rnd.randrange(16)))
        f = evaluate(n, gates, 0)
        if len(set(f)) > 1 and any("wrong" in e for e in check_one(n, gates, 0, f)):
            caught += 1
    BREAK = False
    print(f"must-fail control: wrong removal rule caught on {caught}/500 random circuits")
    if caught == 0:
        nerr += 1
    print("RESULT:", "FAIL" if nerr else "PASS")
    sys.exit(1 if nerr else 0)


if __name__ == "__main__":
    main()
