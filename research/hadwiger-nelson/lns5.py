"""Extend a 5-coloring of P_t to P_{t'} by large-neighborhood repair: keep the old colors of
every vertex farther than r (graph distance in P_{t'}) from the new vertices, fix them by unit
clauses, and let CaDiCaL color the rest; r grows until the restricted formula is satisfiable.
An UNSAT restricted formula only means r was too small (the old colors far away were fixed).

usage: python3 lns5.py CERT.k21 T OUTDIR [--rmax 6] [--timeout 1800]
"""
import argparse, os, sys, time, json, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def child(spec_path):
    from pysat.solvers import Solver
    spec = json.load(open(spec_path))
    n, k, E, fixed = spec['n'], 5, spec['edges'], spec['fixed']
    cl = [[k * v + c for c in range(1, k + 1)] for v in range(n)]
    for i, j in E:
        for c in range(1, k + 1):
            cl.append([-(k * i + c), -(k * j + c)])
    cl += [[k * v + c + 1] for v, c in fixed]
    with Solver(name='cadical195', bootstrap_with=cl) as s:
        t0 = time.time(); r = s.solve()
        out = {'sat': r, 'seconds': round(time.time() - t0, 1)}
        try:
            out['conflicts'] = s.accum_stats().get('conflicts')
        except NotImplementedError:
            pass
        if r:
            pos = set(x for x in s.get_model() if x > 0)
            out['coloring'] = [next(c for c in range(1, k + 1) if k * v + c in pos) - 1 for v in range(n)]
    print(json.dumps(out), flush=True)

def main():
    if len(sys.argv) > 1 and sys.argv[1] == '--child':
        child(sys.argv[2]); return
    ap = argparse.ArgumentParser()
    ap.add_argument('cert'); ap.add_argument('t', type=int); ap.add_argument('outdir')
    ap.add_argument('--rmax', type=int, default=6)
    ap.add_argument('--timeout', type=float, default=1800)
    a = ap.parse_args()
    from closure import g449_parts, closure, edges_of
    lines = [l for l in open(a.cert) if l.strip() and not l.startswith('#')]
    prev = [int(l.split()[12]) for l in lines[1:]]
    F, pts, _, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seed, U, a.t, verbose=False)
    P = P[:s[a.t]]; n = len(P)
    assert [tuple(map(int, l.split()[:12])) for l in lines[1:]] == P[:len(prev)]
    E = edges_of(F, P, 49)
    adj = [[] for _ in range(n)]
    for i, j in E:
        adj[i].append(j); adj[j].append(i)
    dist = [None] * n
    frontier = list(range(len(prev), n))
    for v in frontier:
        dist[v] = 0
    d = 0
    while frontier:
        nxt = []
        for v in frontier:
            for u in adj[v]:
                if dist[u] is None:
                    dist[u] = d + 1; nxt.append(u)
        frontier, d = nxt, d + 1
    os.makedirs(a.outdir, exist_ok=True)
    for r in range(1, a.rmax + 1):
        fixed = [(v, prev[v]) for v in range(len(prev)) if dist[v] is None or dist[v] > r]
        spec = os.path.join(a.outdir, 'spec-P%d-r%d.json' % (a.t, r))
        json.dump({'n': n, 'edges': E, 'fixed': fixed}, open(spec, 'w'))
        t0 = time.time()
        p = subprocess.Popen([sys.executable, os.path.abspath(__file__), '--child', spec], stdout=subprocess.PIPE, text=True)
        try:
            res = json.loads(p.communicate(timeout=a.timeout)[0].strip().splitlines()[-1])
        except subprocess.TimeoutExpired:
            p.kill(); p.wait()
            print('P_%d r=%d: %d free vertices, unknown after %.0fs' % (a.t, r, n - len(fixed), time.time() - t0), flush=True)
            continue
        finally:
            os.remove(spec)
        print('P_%d r=%d: %d free vertices, %s, %s conflicts, %ss' % (
            a.t, r, n - len(fixed), 'SAT' if res['sat'] else 'UNSAT (old colors too rigid)', res.get('conflicts'), res['seconds']), flush=True)
        if res['sat']:
            col = res['coloring']
            assert all(col[i] != col[j] for i, j in E)
            path = os.path.join(a.outdir, 'P%d-5col.k21' % a.t)
            with open(path, 'w') as f:
                f.write('# P_%d of the greedy closure (seed: heptagrams {7/2},{7/3}; 126 H21 unit vectors), with a proper 5-coloring\n' % a.t)
                f.write('P%d 42 12 49 %d\n' % (a.t, n))
                for pt, c in zip(P, col):
                    f.write(' '.join(map(str, pt)) + ' %d\n' % c)
            print('certificate:', path, flush=True)
            return

if __name__ == '__main__':
    main()
