"""Is the greedy closure P_t 5-colorable? Writes each 5-coloring as a certificate file.

usage: python3 scan5.py T[,T...] OUTDIR [--timeout SECONDS]
A certificate is P_t in the unitdist point format (K21 42 12 49 V) with a color per row;
`unitdist graph FILE` re-derives every unit edge exactly and checks the coloring.
"""
import argparse, os, sys, time, threading
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from closure import g449_parts, closure, edges_of

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('ts'); ap.add_argument('outdir')
    ap.add_argument('--timeout', type=float, default=3600)
    ap.add_argument('--solver', default='cadical195')
    ap.add_argument('--k', type=int, default=5)
    a = ap.parse_args()
    from pysat.solvers import Solver
    F, pts, edges, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    ts = [int(x) for x in a.ts.split(',')]
    P, s = closure(F, seed, U, max(ts), verbose=False)
    os.makedirs(a.outdir, exist_ok=True)
    k = a.k
    for t in ts:
        Pt = P[:s[t]]; n = len(Pt)
        E = edges_of(F, Pt, 49)
        cl = [[k * v + c for c in range(1, k + 1)] for v in range(n)]
        for i, j in E:
            for c in range(1, k + 1):
                cl.append([-(k * i + c), -(k * j + c)])
        # color symmetry: a triangle gets colors 1, 2, 3 (any triangle; WLOG)
        adj = [set() for _ in range(n)]
        for i, j in E:
            adj[i].add(j); adj[j].add(i)
        tri = next(((i, j, x) for i, j in E for x in adj[i] & adj[j] if x > j), None)
        if tri:
            for c, v in zip((1, 2, 3), tri):
                cl.append([k * v + c])
        S = Solver(name=a.solver, bootstrap_with=cl)
        timer = threading.Timer(a.timeout, lambda: S.interrupt())
        timer.start()
        t0 = time.time()
        r = S.solve_limited(expect_interrupt=True)
        timer.cancel()
        dt = time.time() - t0
        try:
            conf = S.accum_stats().get('conflicts')
        except NotImplementedError:
            conf = -1
        line = 'P_%d\t%d vertices\t%d edges\tavgdeg %.2f\t%d-colorable: %s\tconflicts %s\t%.0fs' % (
            t, n, len(E), 2 * len(E) / n, k, {True: 'yes', False: 'NO', None: 'unknown (timeout)'}[r], conf, dt)
        if r:
            pos = set(x for x in S.get_model() if x > 0)
            col = [next(c for c in range(1, k + 1) if k * v + c in pos) - 1 for v in range(n)]
            assert all(col[i] != col[j] for i, j in E)
            path = os.path.join(a.outdir, 'P%d-%dcol.k21' % (t, k))
            with open(path, 'w') as f:
                f.write('# P_%d of the greedy closure (seed: heptagrams {7/2},{7/3}; 126 H21 unit vectors), with a proper %d-coloring\n' % (t, k))
                f.write('P%d 42 12 49 %d\n' % (t, n))
                for p, c in zip(Pt, col):
                    f.write(' '.join(map(str, p)) + ' %d\n' % c)
            line += '\t' + path
        S.delete()
        print(line, flush=True)

if __name__ == '__main__':
    main()
