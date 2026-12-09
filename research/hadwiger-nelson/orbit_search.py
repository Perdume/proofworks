"""Search for small non-4-colorable rotation-symmetric subgraphs of the greedy closure P_t.

Heule-Przybocki (arXiv:2611.28518) found G449 = origin + 64 of the 176 rotation orbits of P_27 by
a heuristic: orbit frequencies in trimmed UNSAT cores, then greedy orbit removal, then a hybrid
of 171 graphs on 456 vertices. This script runs a different heuristic on the same space:

  * one CNF over all of P_t with a selector s_v in the at-least-one-color clause of each vertex;
    a candidate orbit set S is tested by assuming s_v (v in S) and -s_v (v not in S);
  * an UNSAT answer comes with CaDiCaL's failed assumptions, a subset of S that is already
    non-4-colorable, so the search jumps straight to the orbits that subset touches;
  * a SAT answer for S - O shows O is needed in S and in every subset of S (monotone), so it
    is never tried again on this branch;
  * color symmetry: origin color 1, first ring vertex color 2 (ring = origin's 7 neighbors).

Each test runs in its own process with a wall-clock limit and a random vertex relabeling (so
different runs give different cores). Nothing here is a proof: a final small candidate must be
re-refuted with the checked pipeline (g449_solve.py / g449_check.py style).

usage: python3 orbit_search.py T OUTDIR [--jobs 4] [--timeout 600] [--seed 1] [--start all|g449]
"""
import argparse, os, sys, time, json, random, subprocess, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

def child(spec_path):
    """Solve one test: spec = {n, k, edges, keep, units, seed}; prints {sat, core, conflicts, seconds}."""
    from pysat.solvers import Solver
    spec = json.load(open(spec_path))
    n, k, E, keep, units, seed = spec['n'], spec['k'], spec['edges'], spec['keep'], spec['units'], spec['seed']
    perm = list(range(n))
    random.Random(seed).shuffle(perm)
    var = lambda v, c: k * perm[v] + c
    sel = lambda v: k * n + 1 + perm[v]
    cl = [[-sel(v)] + [var(v, c) for c in range(1, k + 1)] for v in range(n)]
    for i, j in E:
        for c in range(1, k + 1):
            cl.append([-var(i, c), -var(j, c)])
    random.Random(seed + 1).shuffle(cl)
    keepset = set(keep)
    ass = [sel(v) if v in keepset else -sel(v) for v in range(n)] + [var(v, c) for v, c in units]
    with Solver(name='cadical195', bootstrap_with=cl) as s:
        t0 = time.time()
        r = s.solve(assumptions=ass)
        st = {}
        try:
            st = s.accum_stats()
        except NotImplementedError:
            pass
        out = {'sat': r, 'conflicts': st.get('conflicts'), 'seconds': round(time.time() - t0, 1)}
        if r is False:
            inv = {sel(v): v for v in range(n)}
            out['core'] = sorted(inv[x] for x in (s.get_core() or []) if x in inv)
        elif r:
            pos = set(x for x in s.get_model() if x > 0)
            out['coloring'] = [next((c for c in range(1, k + 1) if var(v, c) in pos), 0) for v in range(n)]
    print(json.dumps(out), flush=True)

def main():
    if len(sys.argv) > 1 and sys.argv[1] == '--child':
        child(sys.argv[2]); return
    ap = argparse.ArgumentParser()
    ap.add_argument('t', type=int); ap.add_argument('outdir')
    ap.add_argument('--k', type=int, default=4)
    ap.add_argument('--jobs', type=int, default=4)
    ap.add_argument('--timeout', type=float, default=600)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--start', default='all', help='all: every orbit of P_t; g449: G449\'s 64 orbits')
    ap.add_argument('--hours', type=float, default=4)
    a = ap.parse_args()
    from closure import g449_parts, closure, edges_of
    F, pts, _, U = g449_parts()
    seedpts = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seedpts, U, a.t, verbose=False)
    P = P[:s[a.t]]
    n, k = len(P), a.k
    E = edges_of(F, P, 49)
    idx = {p: i for i, p in enumerate(P)}
    origin = idx[(0,) * F.d]
    rot = [idx[F.rot(p, 6)] for p in P]
    orbit_of, orbits = [None] * n, []
    for v in range(n):
        if orbit_of[v] is None:
            o = [v]
            while rot[o[-1]] != v:
                o.append(rot[o[-1]])
            for x in o:
                orbit_of[x] = len(orbits)
            orbits.append(o)
    adj = [set() for _ in range(n)]
    for i, j in E:
        adj[i].add(j); adj[j].add(i)
    ring = sorted(adj[origin])
    O0, R0 = orbit_of[origin], orbit_of[ring[0]]
    assert all(orbit_of[r] == R0 for r in ring)
    fixed = {O0, R0}                      # origin and ring orbits stay (symmetry breaking uses them)
    units = [(origin, 1), (ring[0], 2)]
    g449 = {orbit_of[idx[p]] for p in pts if p in idx}
    S = set(range(len(orbits))) if a.start == 'all' else set(g449)
    os.makedirs(a.outdir, exist_ok=True)
    log = open(os.path.join(a.outdir, 'P%d-orbits-seed%d.log' % (a.t, a.seed)), 'a')
    def say(*x):
        line = ' '.join(map(str, x))
        print(line, flush=True); log.write(line + '\n'); log.flush()
    say('P_%d: %d vertices, %d edges, %d orbits (origin + %d of size 7); start %s with %d orbits; G449 has %d' % (
        a.t, n, len(E), len(orbits), len(orbits) - 1, a.start, len(S), len(g449)))
    rng = random.Random(a.seed)
    tmp = tempfile.mkdtemp(prefix='orb', dir=a.outdir)
    me = os.path.abspath(__file__)

    def launch(Sset, tag):
        keep = [v for o in Sset for v in orbits[o]]
        spec = os.path.join(tmp, '%s.json' % tag)
        json.dump({'n': n, 'k': k, 'edges': E, 'keep': keep, 'units': units, 'seed': rng.randrange(1 << 30)}, open(spec, 'w'))
        return subprocess.Popen([sys.executable, me, '--child', spec], stdout=subprocess.PIPE, text=True), time.time()

    # first: is S itself non-colorable, and what core does it give?
    p, t0 = launch(S, 'start')
    res = json.loads(p.communicate()[0].strip().splitlines()[-1])
    if res['sat'] is not False:
        say('start set is colorable or unknown:', res.get('sat')); return
    S = {orbit_of[v] for v in res['core']} | fixed
    say('start: UNSAT in %ss (%s conflicts), core touches %d orbits -> %d vertices' % (res['seconds'], res['conflicts'], len(S), 7 * (len(S) - 1) + 1))
    needed = set(fixed)
    unknown = {}
    best = len(S)
    deadline = time.time() + 3600 * a.hours
    running = {}
    tries = 0
    while time.time() < deadline:
        cand = [o for o in S if o not in needed and unknown.get(o, 0) < 2 and o not in [r[0] for r in running.values()]]
        while cand and len(running) < a.jobs:
            o = rng.choice(cand); cand.remove(o)
            tries += 1
            p, t0 = launch(S - {o}, 't%d' % tries)
            running[p] = (o, t0, frozenset(S))
        if not running:
            break
        time.sleep(1)
        for p in list(running):
            o, t0, base = running[p]
            if p.poll() is None:
                if time.time() - t0 > a.timeout:
                    p.kill(); p.wait(); del running[p]
                    unknown[o] = unknown.get(o, 0) + 1
                    say('  orbit %d: unknown after %.0fs (set %d orbits)' % (o, time.time() - t0, len(base)))
                continue
            res = json.loads(p.stdout.read().strip().splitlines()[-1])
            del running[p]
            if res['sat']:
                if base >= S:                 # S subset of base: o needed in S too (monotone)
                    needed.add(o)
                say('  orbit %d needed (S - O colorable, %s conflicts, %ss); needed %d / %d' % (o, res['conflicts'], res['seconds'], len(needed), len(S)))
            elif res['sat'] is False:
                core = {orbit_of[v] for v in res['core']} | fixed
                if len(core) < len(S) and core <= (base - {o}) | fixed:
                    S = core
                    unknown = {}
                    say('UNSAT without orbit %d: core touches %d orbits -> %d vertices (%s conflicts, %ss)' % (
                        o, len(S), 7 * (len(S) - 1) + 1, res['conflicts'], res['seconds']))
                    if len(S) < best:
                        best = len(S)
                        with open(os.path.join(a.outdir, 'P%d-best-seed%d.txt' % (a.t, a.seed)), 'w') as f:
                            f.write(' '.join(map(str, sorted(S))) + '\n')
                    for q in list(running):       # stale tests on a bigger set: drop them
                        q.kill(); q.wait(); del running[q]
                    break
        if all(o in needed for o in S):
            break
    say('end: %d orbits -> %d vertices; needed %d, unknown %d; G449 orbits in result %d' % (
        len(S), 7 * (len(S) - 1) + 1, len(needed & S), len([o for o in S if o not in needed]), len(S & g449)))
    say('orbits: ' + ' '.join(map(str, sorted(S))))
    for q in list(running):
        q.kill()

if __name__ == '__main__':
    main()
