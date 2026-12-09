#!/usr/bin/env python3
"""usage: q6_min_twins.py q L [START_BOUND]   (writes the best code to q<q>_L<L>_T_minW.txt after each improvement)
q=6, L=4: all single errors and adjacent transpositions detected; minimise the number of undetected
twin errors (ordered (codeword, error) pairs = 2 per unordered pair of twin-related codewords).
Iterative SAT with a totalizer bound on the number of violated twin pairs (pysat, CaDiCaL)."""
import itertools, sys, time
from pysat.formula import CNF
from pysat.card import CardEnc, EncType
from pysat.solvers import Solver
q, L = int(sys.argv[1]), int(sys.argv[2])
words = list(itertools.product(range(q), repeat=L))
idx = {w: i + 1 for i, w in enumerate(words)}
cl = []
for d in range(L):
    for rest in itertools.product(range(q), repeat=L - 1):
        line = [idx[rest[:d] + (s,) + rest[d:]] for s in range(q)]
        cl.append(line)
        for a, b in itertools.combinations(line, 2):
            cl.append([-a, -b])
twin = set()
for w in words:
    for i in range(L - 1):
        a, b = w[i], w[i + 1]
        if a != b:
            u, v = idx[w], idx[w[:i] + (b, a) + w[i + 2:]]
            cl.append([-min(u, v), -max(u, v)])
        else:
            for c in range(q):
                if c != a:
                    u, v = idx[w], idx[w[:i] + (c, c) + w[i + 2:]]
                    twin.add((min(u, v), max(u, v)))
nv = len(words)
relax = []
for u, v in sorted(twin):
    nv += 1
    relax.append(nv)
    cl.append([-u, -v, nv])      # r >= (u and v)
# symmetry breaking: relabel so that the codeword with prefix 000 is 0000? (not used: keep exact)
best = None
k = int(sys.argv[3]) if len(sys.argv) > 3 else len(twin)
t0 = time.time()
while True:
    enc = CardEnc.atmost(lits=relax, bound=k, top_id=nv, encoding=EncType.seqcounter)
    with Solver(name='cadical195', bootstrap_with=cl + enc.clauses) as s:
        ok = s.solve()
        if not ok:
            print(f"UNSAT with at most {k} undetected twin pairs ({time.time()-t0:.1f}s)", flush=True)
            break
        m = set(x for x in s.get_model() if x > 0)
        used = sum(1 for (u, v) in sorted(twin) if u in m and v in m)
        print(f"SAT: {used} undetected twin pairs = {2*used} ordered twin errors ({time.time()-t0:.1f}s)", flush=True)
        best = (used, [w for w in words if idx[w] in m])
        with open(f'q{q}_L{L}_T_minW.txt', 'w') as f:
            for w in best[1]:
                f.write(' '.join(map(str, w)) + '\n')
        if used == 0:
            break
        k = used - 1
if best:
    print(f"best: {best[0]} pairs, code in q{q}_L{L}_T_minW.txt")
