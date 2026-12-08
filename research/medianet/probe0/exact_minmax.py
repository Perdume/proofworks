# Probe 2b: exact min/max-op complexity of median-of-n. By the 0-1 principle a min/max program computes the
# median iff the same AND/OR circuit computes MAJ_n, and (monotonicity) it suffices to check the two weight
# slices around n/2. SAT exact synthesis (fan-in 2, free fan-out) vs live ops of best known CE networks.
import itertools, time, sys, multiprocessing as mp
from pysat.solvers import Cadical153
from pysat.card import CardEnc
NETS = {5: [(0,1),(2,3),(0,2),(1,3),(2,4),(1,2),(2,4)],
        7: [(0,6),(1,2),(3,4),(0,2),(1,4),(3,5),(0,1),(2,5),(4,6),(1,3),(2,4),(3,4),(2,3)],
        9: [(0,7),(1,2),(3,5),(4,8),(0,2),(1,5),(3,8),(4,7),(0,3),(1,4),(2,8),(5,7),(3,4),(5,6),(2,5),(4,6),(2,3),(4,5),(3,4)]}
def check_and_live(n, ce):
    ok = all(sorted(v)[n//2] == (lambda w: [w.__setitem__(a, min(w[a], w[b])) or w.__setitem__(b, max(v0, w[b])) for a, b in ce
             for v0 in [w[a]]] and w[n//2])(list(v)) for v in itertools.product((0, 1), repeat=n))
    live, ops = {n // 2}, 0
    for a, b in reversed(ce): ops += (a in live) + (b in live); live |= {a, b} if live & {a, b} else set()
    return ok, ops
def synth(n, g, budget):
    k = n // 2 + 1; rows = [r for r in itertools.product((0, 1), repeat=n) if sum(r) in (k - 1, k)]
    top = [0]; cl = []
    def new(): top[0] += 1; return top[0]
    val = lambda node, r: (bool(rows[r][node]) if node < n else X[node][r])
    def add(c):                           # literals may be python bools (constants from input rows)
        if any(l is True for l in c): return
        cl.append([l for l in c if l is not False])
    neg = lambda l: (not l) if isinstance(l, bool) else -l
    S = {i: {(a, b): new() for a in range(i) for b in range(a + 1, i)} for i in range(n, n + g)}
    T = {i: new() for i in S}; X = {i: [new() for _ in rows] for i in S}
    for i in S:
        e = CardEnc.equals(list(S[i].values()), 1, top_id=top[0]); cl += e.clauses; top[0] = max(top[0], e.nv)
        if i < n + g - 1: add([S[j][p] for j in S if j > i for p in S[j] if i in p])     # no dead gates
        if i + 1 < n + g:                 # canonical order: adjacent independent gates sorted by operand pair
            for p, sp in S[i].items():
                for q, sq in S[i + 1].items():
                    if i not in q and (q[1], q[0]) < (p[1], p[0]): add([-sp, -sq])
        for (a, b), s in S[i].items():
            for r in range(len(rows)):
                y, xa, xb, t = X[i][r], val(a, r), val(b, r), T[i]
                add([-s, t, -y, xa]); add([-s, t, -y, xb]); add([-s, t, y, neg(xa), neg(xb)])   # AND = min
                add([-s, -t, y, neg(xa)]); add([-s, -t, y, neg(xb)]); add([-s, -t, -y, xa, xb]) # OR  = max
    add([S[n][(0, 1)]]); add([-T[n]])     # MAJ symmetric + self-dual: first gate = min(x0, x1) w.l.o.g.
    for r, row in enumerate(rows): add([X[n + g - 1][r] if sum(row) >= k else -X[n + g - 1][r]])
    q = mp.Queue(); pr = mp.Process(target=lambda: q.put(Cadical153(bootstrap_with=cl).solve())); t0 = time.time()
    pr.start(); pr.join(budget); res = q.get() if not pr.is_alive() else None; pr.kill()
    return res, time.time() - t0, top[0], len(cl)
for n in (3, 5, 7):
    ok, live = check_and_live(n, NETS[n]) if n in NETS else (True, 4)
    print(f"MAJ_{n}: best CE network {'verified' if ok else 'BROKEN'}, live min/max ops = {live}", flush=True)
    for g in range(live, 0, -1):
        res, t, nv, nc = synth(n, g, budget=float(sys.argv[1]) if len(sys.argv) > 1 else 300)
        print(f"  gates={g:2d} vars={nv:7d} clauses={nc:8d} -> {dict([(True,'SAT'),(False,'UNSAT'),(None,'TIMEOUT')])[res]} in {t:.2f}s", flush=True)
        if res is not True: break
for n in (9,): print(f"MAJ_9: best CE network verified={check_and_live(9, NETS[9])[0]}, live min/max ops = {check_and_live(9, NETS[9])[1]}")
