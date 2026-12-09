"""Certificates that G449 is vertex-critical: a 4-coloring of G449 - v for one v per rotation orbit.

usage: python3 g449_critical.py G449.k21 OUT [--jobs 4]
Each output line is `v c_0 ... c_448` (c_v is written as 0 and ignored). Check with
`unitdist critical G449.k21 --colors 4 --step 6 --certs OUT`.
"""
import argparse, os, sys, time
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from g449_cubes import load

def work(v):
    from pysat.solvers import Solver
    k = 4
    cl = [[k * u + c for c in range(1, k + 1)] for u in range(N) if u != v]
    for i, j in EDGES:
        if v not in (i, j):
            for c in range(1, k + 1):
                cl.append([-(k * i + c), -(k * j + c)])
    s = Solver(name='cadical195', bootstrap_with=cl)
    t = time.time()
    r = s.solve()
    conf = s.accum_stats().get('conflicts')
    col = None
    if r:
        pos = set(x for x in s.get_model() if x > 0)
        col = [0 if u == v else next(c for c in range(1, k + 1) if k * u + c in pos) - 1 for u in range(N)]
    s.delete()
    return v, r, conf, time.time() - t, col

def init(n, edges):
    global N, EDGES
    N, EDGES = n, edges

if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('graph'); ap.add_argument('out')
    ap.add_argument('--jobs', type=int, default=4)
    a = ap.parse_args()
    F, pts, edges = load(a.graph)
    idx = {p: i for i, p in enumerate(pts)}
    rot = [idx[F.rot(p, 6)] for p in pts]
    reps, seen = [], set()
    for v in range(len(pts)):
        if v not in seen:
            reps.append(v)
            x = v
            while x not in seen:
                seen.add(x); x = rot[x]
    done = set()
    if os.path.exists(a.out):
        done = {int(ln.split()[0]) for ln in open(a.out) if ln.strip() and not ln.startswith('#')}
    todo = [v for v in reps if v not in done]
    print('orbit representatives', len(reps), 'to do', len(todo), flush=True)
    with Pool(a.jobs, initializer=init, initargs=(len(pts), edges)) as p, open(a.out, 'a') as f:
        for v, r, conf, dt, col in p.imap_unordered(work, todo):
            print('G449 -', v, '4-colorable' if r else 'NOT 4-colorable', conf, 'conflicts', '%.0fs' % dt, flush=True)
            if r:
                f.write('%d %s\n' % (v, ' '.join(map(str, col)))); f.flush()
