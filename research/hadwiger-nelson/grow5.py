"""Grow 5-colorings along the greedy closure: P_t is a prefix of P_{t+s}, so a 5-coloring of P_t
seeds the solver's phases for P_{t+s} (CaDiCaL via pysat, each solve in its own process with a
wall-clock limit). The largest P_t reached is the strongest "not a 6-chromatic graph" certificate
this family gives; where it stalls is where a 6-chromatic candidate would have to come from.

usage: python3 grow5.py CERT.k21 OUTDIR --to T [--step S] [--timeout SECONDS]
CERT is a P_t certificate written by scan5.py / pt_cubes.py (its label gives t).
"""
import argparse, os, sys, time, json, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def child(spec_path):
    from pysat.solvers import Solver
    spec = json.load(open(spec_path))
    n, k, E, phases = spec['n'], spec['k'], spec['edges'], spec['phases']
    cl = [[k * v + c for c in range(1, k + 1)] for v in range(n)]
    for i, j in E:
        for c in range(1, k + 1):
            cl.append([-(k * i + c), -(k * j + c)])
    with Solver(name='cadical195', bootstrap_with=cl) as s:
        s.set_phases(phases)
        t0 = time.time()
        r = s.solve()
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
    ap.add_argument('cert'); ap.add_argument('outdir')
    ap.add_argument('--to', type=int, required=True)
    ap.add_argument('--step', type=int, default=5)
    ap.add_argument('--timeout', type=float, default=1800)
    a = ap.parse_args()
    from closure import g449_parts, closure, edges_of
    lines = [l for l in open(a.cert) if l.strip() and not l.startswith('#')]
    label = lines[0].split()[0]
    t = int(label[1:])
    prev = [int(l.split()[12]) for l in lines[1:]]
    F, pts, _, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seed, U, a.to, verbose=False)
    assert [tuple(map(int, l.split()[:12])) for l in lines[1:]] == P[:len(prev)], 'certificate is not a prefix of the closure'
    os.makedirs(a.outdir, exist_ok=True)
    k = 5
    while t + a.step <= a.to:
        t2 = t + a.step
        Pt = P[:s[t2]]; n = len(Pt)
        E = edges_of(F, Pt, 49)
        phases = [(k * v + c + 1) * (1 if c == prev[v] else -1) for v in range(len(prev)) for c in range(k)]
        spec = os.path.join(a.outdir, 'spec-P%d.json' % t2)
        json.dump({'n': n, 'k': k, 'edges': E, 'phases': phases}, open(spec, 'w'))
        t0 = time.time()
        p = subprocess.Popen([sys.executable, os.path.abspath(__file__), '--child', spec], stdout=subprocess.PIPE, text=True)
        try:
            res = json.loads(p.communicate(timeout=a.timeout)[0].strip().splitlines()[-1])
        except subprocess.TimeoutExpired:
            p.kill(); p.wait()
            print('P_%d\t%d vertices\t%d edges\tavgdeg %.2f\t5-colorable: unknown after %.0fs (seeded by P_%d)' % (
                t2, n, len(E), 2 * len(E) / n, time.time() - t0, t), flush=True)
            break
        os.remove(spec)
        if not res['sat']:
            print('P_%d\t%d vertices\t5-colorable: NO (unchecked; needs a proof)' % (t2, n), flush=True)
            break
        col = res['coloring']
        assert all(col[i] != col[j] for i, j in E)
        kept = sum(1 for v in range(len(prev)) if col[v] == prev[v])
        path = os.path.join(a.outdir, 'P%d-5col.k21' % t2)
        with open(path, 'w') as f:
            f.write('# P_%d of the greedy closure (seed: heptagrams {7/2},{7/3}; 126 H21 unit vectors), with a proper 5-coloring\n' % t2)
            f.write('P%d 42 12 49 %d\n' % (t2, n))
            for pt, c in zip(Pt, col):
                f.write(' '.join(map(str, pt)) + ' %d\n' % c)
        print('P_%d\t%d vertices\t%d edges\tavgdeg %.2f\t5-colorable: yes\tconflicts %s\t%ss\tkept %d/%d old colors\t%s' % (
            t2, n, len(E), 2 * len(E) / n, res.get('conflicts'), res['seconds'], kept, len(prev), path), flush=True)
        t, prev = t2, col

if __name__ == '__main__':
    main()
