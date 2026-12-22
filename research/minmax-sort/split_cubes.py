#!/usr/bin/env python3
"""Cubes for the M(5) split formula (split_cnf.py 5 15 ... --map MAP.json), for run_cubes_stream.sh.

The first gate is fixed (AND of inputs 0 and 1), so the tree splits on the second gate (signal 6): one cube
per choice of left operand a, right operand b > a and type (30 cubes). Nine of them were not refuted within
20 s by kissat; each of those is split again on the third gate (signal 7, 42 choices). The 21 + 9 x 42 = 399
leaves are the lines "index name | unit literals". Each gate has exactly one left and one right operand
(one-hot) in the formula, so the leaves cover every model; prove_sort5_split.sh also refutes the formula with
the negation of every leaf (the cover check), which does not depend on that argument.

usage: split_cubes.py MAP.json > cubes.txt"""
import json, sys

LIVE = ["OR(0,1)", "OR(0,2)", "AND(0,2)", "OR(1,2)", "AND(1,2)", "OR(2,3)", "AND(2,3)", "OR(2,5)", "AND(2,5)"]


def options(m, i):
    out = []
    for a, la in m["l"][str(i)].items():
        for b, rb in m["r"][str(i)].items():
            if int(b) > int(a):
                for t in (1, -1):
                    out.append((f"{'OR' if t > 0 else 'AND'}({a},{b})", [la, rb, t * m["t"][str(i)]]))
    return out


def leaves(m):
    n = m["n"]
    first = options(m, n + 1)
    assert sorted(name for name, _ in first if name in LIVE) == sorted(LIVE)
    out = [(f"g{n + 1}={name}", units) for name, units in first if name not in LIVE]
    for name, units in first:
        if name in LIVE:
            out += [(f"g{n + 1}={name} g{n + 2}={n2}", units + u2) for n2, u2 in options(m, n + 2)]
    return out


if __name__ == "__main__":
    m = json.load(open(sys.argv[1]))
    for i, (name, units) in enumerate(leaves(m)):
        print(f"{i} {name} | {' '.join(map(str, units))}")
