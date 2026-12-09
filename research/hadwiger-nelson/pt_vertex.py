"""Which vertices v of G449 are necessary in P_t, i.e. P_t - v is 4-colorable?

If P_t - v is 4-colorable, every non-4-colorable subgraph of P_t contains v. If that holds for
all 449 vertices of G449 (one per rotation orbit suffices: the rotation maps P_t to itself),
G449 is the only minimal non-4-colorable subgraph of P_t. If P_t - v is not 4-colorable, P_t - v
holds a 5-chromatic unit-distance graph that avoids v, a different one from G449, which can
then be minimized (maybe below 449 vertices).

One CNF with a selector per vertex: the at-least-one-color clause of v is (-s_v | v_1 | ... | v_k),
so assuming -s_v removes v (it may stay uncolored) and s_u keeps every other vertex. Colors of a
triangle away from v are fixed by assumptions (color symmetry). Each test runs in its own
process with a wall-clock limit (pt_cubes.child).

usage: python3 pt_vertex.py T OUTDIR [--jobs 4] [--timeout 600]
Writes OUTDIR/P<T>-vertex.tsv and certificates OUTDIR/P<T>-necessary.txt
(`v c_0 ... c_{n-1}`, the format of `unitdist critical`, colors 0..3, c_v ignored).
"""
import argparse, os, sys, time, json, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('t', type=int); ap.add_argument('outdir')
    ap.add_argument('--k', type=int, default=4)
    ap.add_argument('--jobs', type=int, default=4)
    ap.add_argument('--timeout', type=float, default=600)
    a = ap.parse_args()
    from closure import g449_parts, closure, edges_of
    F, pts, _, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seed, U, a.t, verbose=False)
    P = P[:s[a.t]]
    origin = (0,) * F.d
    if origin not in set(P):
        P = P + [origin]
    n, k = len(P), a.k
    E = edges_of(F, P, 49)
    idx = {p: i for i, p in enumerate(P)}
    missing = [p for p in pts if p not in idx]
    assert not missing, '%d G449 points are not in P_%d' % (len(missing), a.t)
    rot = [idx[F.rot(p, 6)] for p in P]
    adj = [set() for _ in range(n)]
    for i, j in E:
        adj[i].add(j); adj[j].add(i)
    # one representative per rotation orbit of G449's vertices
    reps, seen = [], set()
    for p in pts:
        v = idx[p]
        if v in seen:
            continue
        o = [v]
        while rot[o[-1]] != v:
            o.append(rot[o[-1]])
        seen.update(o)
        reps.append(v)
    tris = [(i, j, x) for i, j in E for x in sorted(adj[i] & adj[j]) if x > j]
    os.makedirs(a.outdir, exist_ok=True)
    cnf = os.path.join(a.outdir, 'P%d-%d-sel.cnf' % (a.t, k))
    sel = lambda v: k * n + 1 + v
    with open(cnf, 'w') as f:
        f.write('p cnf %d %d\n' % (k * n + n, n + k * len(E)))
        for v in range(n):
            f.write('%d %s 0\n' % (-sel(v), ' '.join(str(k * v + c) for c in range(1, k + 1))))
        for i, j in E:
            for c in range(1, k + 1):
                f.write('%d %d 0\n' % (-(k * i + c), -(k * j + c)))
    print('P_%d: %d vertices, %d edges; %d G449 orbit representatives' % (a.t, n, len(E), len(reps)), flush=True)
    tsv = open(os.path.join(a.outdir, 'P%d-vertex.tsv' % a.t), 'a')
    certs = open(os.path.join(a.outdir, 'P%d-necessary.txt' % a.t), 'a')
    me = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'pt_cubes.py')
    todo, running = list(reps), {}
    while todo or running:
        while todo and len(running) < a.jobs:
            v = todo.pop(0)
            tri = next(T for T in tris if v not in T)
            ass = [sel(u) for u in range(n) if u != v] + [-sel(v)] + [k * x + c for c, x in zip((1, 2, 3), tri)]
            model = os.path.join(a.outdir, 'model-v%d.txt' % v)
            p = subprocess.Popen([sys.executable, me, '--child', cnf, ','.join(map(str, ass)), model],
                                 stdout=subprocess.PIPE, text=True)
            running[p] = (v, time.time(), model)
        time.sleep(1)
        for p in list(running):
            v, t0, model = running[p]
            if p.poll() is None:
                if time.time() - t0 > a.timeout:
                    p.kill(); p.wait(); del running[p]
                    tsv.write('%d\tunknown\t\t%.0f\n' % (v, time.time() - t0)); tsv.flush()
                    print(v, 'unknown', flush=True)
                continue
            del running[p]
            res = json.loads(p.stdout.read().strip().splitlines()[-1])
            verdict = 'colorable' if res['sat'] else 'NOT colorable'
            tsv.write('%d\t%s\t%s\t%s\n' % (v, verdict, res['conflicts'], res['seconds'])); tsv.flush()
            print(v, verdict, res['conflicts'], res['seconds'], flush=True)
            if res['sat']:
                pos = set(map(int, open(model).read().split()))
                col = [next((c for c in range(1, k + 1) if k * u + c in pos), 1) - 1 for u in range(n)]
                assert all(col[i] != col[j] for i, j in E if v not in (i, j))
                certs.write('%d %s\n' % (v, ' '.join(map(str, col)))); certs.flush()
                os.remove(model)

if __name__ == '__main__':
    main()
