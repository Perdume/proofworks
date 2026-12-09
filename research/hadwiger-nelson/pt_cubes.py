"""Cube-split k-coloring search on the greedy closure P_t (6-chromatic candidates when k = 5).

The origin of P_t has exactly 7 neighbors, one orbit of the 7-fold rotation xi^6 (the ring).
Every k-coloring can be permuted so the origin has color 1, and then the ring's color word
lies in {2..k}^7; rotating the graph shifts the word cyclically and permuting colors 2..k
relabels it, so one representative per Z7 x S_{k-1} orbit covers every coloring.

Each cube (origin = 1, ring = word) is solved by CaDiCaL (pysat) in its own process with a
wall-clock limit. A SAT cube gives a k-coloring of P_t, written as a certificate that
`unitdist graph FILE --colors K` re-checks exactly. UNSAT/unknown cubes are only logged here:
a "not k-colorable" claim needs every cube refuted with a checked proof (see g449_check.py).

usage: python3 pt_cubes.py T OUTDIR [--k 5] [--jobs 4] [--timeout 600] [--stop-on-sat]
"""
import argparse, os, sys, time, json, random, subprocess, itertools
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def canon(w):
    """Smallest relabeled cyclic shift: colors renamed 2, 3, ... in order of first appearance."""
    best = None
    m = len(w)
    for s in range(m):
        r = w[s:] + w[:s]
        ren = {}
        out = tuple(ren.setdefault(c, 2 + len(ren)) for c in r)
        if best is None or out < best:
            best = out
    return best

def words(k, m=7):
    return sorted({canon(w) for w in itertools.product(range(2, k + 1), repeat=m)})

def child(cnf, assumptions, model_out):
    from pysat.formula import CNF
    from pysat.solvers import Solver
    f = CNF(from_file=cnf)
    with Solver(name='cadical195', bootstrap_with=f.clauses) as s:
        t0 = time.time()
        r = s.solve(assumptions=assumptions)
        st = {}
        try:
            st = s.accum_stats()
        except NotImplementedError:
            pass
        if r:
            with open(model_out, 'w') as fo:
                fo.write(' '.join(str(x) for x in s.get_model() if x > 0) + '\n')
        print(json.dumps({'sat': r, 'conflicts': st.get('conflicts'), 'seconds': round(time.time() - t0, 1)}), flush=True)

def main():
    if len(sys.argv) > 1 and sys.argv[1] == '--child':
        child(sys.argv[2], [int(x) for x in sys.argv[3].split(',')], sys.argv[4])
        return
    ap = argparse.ArgumentParser()
    ap.add_argument('t', type=int); ap.add_argument('outdir')
    ap.add_argument('--k', type=int, default=5)
    ap.add_argument('--jobs', type=int, default=4)
    ap.add_argument('--timeout', type=float, default=600)
    ap.add_argument('--stop-on-sat', action='store_true')
    ap.add_argument('--shuffle', type=int, default=0, help='random order with this seed (0: sorted)')
    ap.add_argument('--limit', type=int, default=0, help='try at most this many cubes')
    a = ap.parse_args()
    from closure import g449_parts, closure, edges_of
    F, pts, _, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seed, U, a.t, verbose=False)
    P = P[:s[a.t]]
    n, k = len(P), a.k
    E = edges_of(F, P, 49)
    idx = {p: i for i, p in enumerate(P)}
    origin = idx[(0,) * F.d]
    adj = [set() for _ in range(n)]
    for i, j in E:
        adj[i].add(j); adj[j].add(i)
    ring0 = min(adj[origin])
    ring = [ring0]
    for _ in range(6):
        ring.append(idx[F.rot(P[ring[-1]], 6)])
    assert sorted(ring) == sorted(adj[origin]), 'ring is not the rotation orbit of the origin neighbors'
    assert all(idx.get(F.rot(p, 6)) is not None for p in P), 'rotation is not a symmetry of P_t'
    os.makedirs(a.outdir, exist_ok=True)
    cnf = os.path.join(a.outdir, 'P%d-%d.cnf' % (a.t, k))
    with open(cnf, 'w') as f:
        f.write('p cnf %d %d\n' % (k * n + k, n + k * len(E)))
        for v in range(n):
            f.write(' '.join(str(k * v + c) for c in range(1, k + 1)) + ' 0\n')
        for i, j in E:
            for c in range(1, k + 1):
                f.write('%d %d 0\n' % (-(k * i + c), -(k * j + c)))
    W = words(k)
    if a.shuffle:
        random.Random(a.shuffle).shuffle(W)
    if a.limit:
        W = W[:a.limit]
    print('P_%d: %d vertices, %d edges, origin %d, ring %s; %d cubes for %d colors' % (a.t, n, len(E), origin, ring, len(words(k)), k), flush=True)
    log = open(os.path.join(a.outdir, 'P%d-%d-cubes.tsv' % (a.t, k)), 'a')
    running = {}
    todo = list(W)
    found = None
    while todo or running:
        while todo and len(running) < a.jobs and not (found and a.stop_on_sat):
            w = todo.pop(0)
            ass = [k * origin + 1] + [k * v + c for v, c in zip(ring, w)]
            model = os.path.join(a.outdir, 'model-%s.txt' % ''.join(map(str, w)))
            p = subprocess.Popen([sys.executable, os.path.abspath(__file__), '--child', cnf, ','.join(map(str, ass)), model],
                                 stdout=subprocess.PIPE, text=True)
            running[p] = (w, time.time(), model)
        if found and a.stop_on_sat and not todo:
            pass
        time.sleep(1)
        for p in list(running):
            w, t0, model = running[p]
            word = ''.join(map(str, w))
            if p.poll() is None:
                if time.time() - t0 > a.timeout or (found and a.stop_on_sat):
                    p.kill(); p.wait()
                    log.write('%s\tunknown\t\t%.0f\n' % (word, time.time() - t0)); log.flush()
                    print(word, 'unknown (killed after %.0fs)' % (time.time() - t0), flush=True)
                    del running[p]
                continue
            res = json.loads(p.stdout.read().strip().splitlines()[-1])
            del running[p]
            verdict = 'SAT' if res['sat'] else 'UNSAT'
            log.write('%s\t%s\t%s\t%s\n' % (word, verdict, res['conflicts'], res['seconds'])); log.flush()
            print(word, verdict, res['conflicts'], res['seconds'], flush=True)
            if res['sat'] and not found:
                pos = set(map(int, open(model).read().split()))
                col = [next(c for c in range(1, k + 1) if k * v + c in pos) - 1 for v in range(n)]
                assert all(col[i] != col[j] for i, j in E)
                found = os.path.join(a.outdir, 'P%d-%dcol.k21' % (a.t, k))
                with open(found, 'w') as f:
                    f.write('# P_%d of the greedy closure (seed: heptagrams {7/2},{7/3}; 126 H21 unit vectors), with a proper %d-coloring (cube %s)\n' % (a.t, k, word))
                    f.write('P%d 42 12 49 %d\n' % (a.t, n))
                    for pt, c in zip(P, col):
                        f.write(' '.join(map(str, pt)) + ' %d\n' % c)
                print('certificate:', found, flush=True)
                if a.stop_on_sat:
                    todo = []
    print('done; certificate:', found, flush=True)

if __name__ == '__main__':
    main()
