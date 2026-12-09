#!/usr/bin/env python3
"""Independent cross-check encoder, no symmetry breaking and no care-set reduction.

CNF for "some fan-in-2 AND/OR circuit with h gates (output = last gate) computes THR_k^n on all
2^n inputs". Unused gates are allowed, so the CNF is satisfiable iff the monotone size of
THR_k^n is at most h: one UNSAT answer at h = s - 1 is a lower bound of s by itself. It shares no
code with maj_cnf.py; it is slower, and used to cross-check small entries of the THR table.

usage: naive_cnf.py N K H [-o OUT.cnf]
"""
import itertools, sys

n, k, h = (int(a) for a in sys.argv[1:4])
rows = list(itertools.product((0, 1), repeat=n))
cl, top = [], [0]


def var():
    top[0] += 1
    return top[0]


val = {a: [bool(r[a]) for r in rows] for a in range(n)}      # node -> list of bool or var
for i in range(n, n + h):
    pairs = list(itertools.combinations(range(i), 2))
    sel = {p: var() for p in pairs}
    t = var()                                                  # 0 = AND, 1 = OR
    cl.append(list(sel.values()))
    for p, q in itertools.combinations(sel.values(), 2):
        cl.append([-p, -q])
    out = [var() for _ in rows]
    for (a, b), s in sel.items():
        for ri in range(len(rows)):
            y, u, w = out[ri], val[a][ri], val[b][ri]
            # y = t ? (u or w) : (u and w), under selector s; u, w are bools or vars
            for uu in (0, 1):
                for ww in (0, 1):
                    if isinstance(u, bool) and u != bool(uu):
                        continue
                    if isinstance(w, bool) and w != bool(ww):
                        continue
                    cond = [-s]
                    if not isinstance(u, bool):
                        cond.append(-u if uu else u)
                    if not isinstance(w, bool):
                        cond.append(-w if ww else w)
                    cl.append(cond + [t, y if (uu and ww) else -y])
                    cl.append(cond + [-t, y if (uu or ww) else -y])
    val[i] = out
for ri, r in enumerate(rows):
    y = val[n + h - 1][ri]
    cl.append([y if sum(r) >= k else -y])
f = open(sys.argv[sys.argv.index("-o") + 1], "w") if "-o" in sys.argv else sys.stdout
f.write(f"c naive THR_{k}^{n} size <= {h}\np cnf {top[0]} {len(cl)}\n")
f.write("".join(" ".join(map(str, c)) + " 0\n" for c in cl))
