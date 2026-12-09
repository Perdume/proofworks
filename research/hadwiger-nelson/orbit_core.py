"""Shrink a non-4-colorable rotation-symmetric subgraph of P_t with checked clause cores.

A candidate is an orbit set S (origin and ring orbits always in). Test(S):
  * the 53 symmetry cubes (origin color 1, ring word in {2,3,4}^7 up to Z7 x S3) of the
    4-coloring CNF of P_t[S] are solved by CaDiCaL (pysat) with a DRUP proof;
  * any SAT cube: S is 4-colorable (the model is a coloring), stop;
  * otherwise each proof is checked by `unitdist drup --core`; a vertex whose
    at-least-one-color clause is in no cube's core can be dropped (setting it uncolored
    satisfies its edge clauses), so the union of core vertices, closed under rotation,
    is again non-4-colorable (and every cube refutation was checked).
Iterating Test on its own core shrinks S until it is stable; then single orbits are tried
for removal (greedy, random order). Splitting into cubes is what makes this affordable:
P_27 as one formula was still open after an hour, its cubes take 4-25 s each.

usage: python3 orbit_core.py T OUTDIR [--jobs 3] [--seed 1] [--greedy-hours 2]
"""
import argparse, itertools, os, sys, time, random, subprocess, json
from concurrent.futures import ProcessPoolExecutor, as_completed
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BIN = os.path.join(ROOT, 'target', 'release', 'unitdist')

def canon(w):
    best = None
    for s in range(len(w)):
        r = w[s:] + w[:s]
        ren = {}
        out = tuple(ren.setdefault(c, 2 + len(ren)) for c in r)
        best = out if best is None or out < best else best
    return best

WORDS = sorted({canon(w) for w in itertools.product((2, 3, 4), repeat=7)})

def cube_job(args):
    """Solve one cube of the induced subgraph; on UNSAT check the proof and return core vertices."""
    from pysat.solvers import Solver
    verts, E, units, workdir, tag, k = args
    loc = {v: i for i, v in enumerate(verts)}
    m = len(verts)
    cl = [[k * i + c for c in range(1, k + 1)] for i in range(m)]
    for a, b in E:
        if a in loc and b in loc:
            for c in range(1, k + 1):
                cl.append([-(k * loc[a] + c), -(k * loc[b] + c)])
    cl += [[k * loc[v] + c] for v, c in units]
    t0 = time.time()
    with Solver(name='cadical195', bootstrap_with=cl, with_proof=True) as s:
        r = s.solve()
        if r:
            pos = set(x for x in s.get_model() if x > 0)
            col = {v: next(c for c in range(1, k + 1) if k * loc[v] + c in pos) for v in verts}
            return tag, 'SAT', col, time.time() - t0
        proof = s.get_proof()
    cnf = os.path.join(workdir, tag + '.cnf')
    prf = os.path.join(workdir, tag + '.drup')
    core = os.path.join(workdir, tag + '.core')
    with open(cnf, 'w') as f:
        f.write('p cnf %d %d\n' % (k * m, len(cl)))
        f.writelines(' '.join(map(str, c)) + ' 0\n' for c in cl)
    with open(prf, 'w') as f:
        f.writelines(l + '\n' for l in proof)
    out = subprocess.run([BIN, 'drup', cnf, prf, '--core', core], capture_output=True, text=True)
    ok = 's VERIFIED UNSAT' in out.stdout
    used = set()
    if ok:
        for ln in open(core):
            i = int(ln) - 1
            if i < m:
                used.add(verts[i])
    for p in (cnf, prf, core):
        os.remove(p)
    return tag, ('UNSAT' if ok else 'CHECK-FAILED'), used, time.time() - t0

class Space:
    def __init__(self, t):
        from closure import g449_parts, closure, edges_of
        F, pts, _, U = g449_parts()
        seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
        P, s = closure(F, seed, U, t, verbose=False)
        P = P[:s[t]]
        self.P, self.n = P, len(P)
        self.E = edges_of(F, P, 49)
        idx = {p: i for i, p in enumerate(P)}
        self.origin = idx[(0,) * F.d]
        rot = [idx[F.rot(p, 6)] for p in P]
        self.orbit_of, self.orbits = [None] * self.n, []
        for v in range(self.n):
            if self.orbit_of[v] is None:
                o = [v]
                while rot[o[-1]] != v:
                    o.append(rot[o[-1]])
                for x in o:
                    self.orbit_of[x] = len(self.orbits)
                self.orbits.append(o)
        adj = {v: set() for v in range(self.n)}
        for a, b in self.E:
            adj[a].add(b); adj[b].add(a)
        r0 = min(adj[self.origin])
        self.ring = [r0]
        for _ in range(6):
            self.ring.append(rot[self.ring[-1]])
        assert sorted(self.ring) == sorted(adj[self.origin])
        self.fixed = {self.orbit_of[self.origin], self.orbit_of[r0]}
        self.g449 = {self.orbit_of[idx[p]] for p in pts if p in idx}

    def verts(self, S):
        return sorted(v for o in S for v in self.orbits[o])

def test(space, S, pool, workdir, tag):
    """('SAT', coloring) or ('UNSAT', core orbit set) or ('FAILED', None)."""
    verts = space.verts(S)
    jobs = []
    for w in WORDS:
        units = [(space.origin, 1)] + list(zip(space.ring, w))
        jobs.append(pool.submit(cube_job, (verts, space.E, units, workdir, '%s-%s' % (tag, ''.join(map(str, w))), 4)))
    used = set()
    per_cube = []
    result = None
    for f in as_completed(jobs):
        cube, verdict, data, secs = f.result()
        if verdict == 'SAT':
            result = ('SAT', data)
            break
        if verdict != 'UNSAT':
            result = ('FAILED', cube)
            break
        used |= data
        per_cube.append(sorted(data))
    if result:
        for j in jobs:
            j.cancel()
        # let running cubes finish (cancel only stops queued ones); their results are ignored
        for j in jobs:
            if not j.cancelled():
                try:
                    j.result()
                except Exception:
                    pass
        return result
    core = {space.orbit_of[v] for v in used} | space.fixed
    test.per_cube = per_cube
    return 'UNSAT', core

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('t', type=int); ap.add_argument('outdir')
    ap.add_argument('--jobs', type=int, default=3)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--greedy-hours', type=float, default=2)
    ap.add_argument('--threshold', action='store_true', help='after the first refutation, binary-search an orbit-frequency threshold')
    ap.add_argument('--start', default='', help='file with an orbit list to start from (default: all orbits)')
    a = ap.parse_args()
    space = Space(a.t)
    os.makedirs(a.outdir, exist_ok=True)
    work = os.path.join(a.outdir, 'work-seed%d' % a.seed)
    os.makedirs(work, exist_ok=True)
    log = open(os.path.join(a.outdir, 'P%d-core-seed%d.log' % (a.t, a.seed)), 'a')
    def say(*x):
        line = time.strftime('%H:%M:%S ') + ' '.join(map(str, x))
        print(line, flush=True); log.write(line + '\n'); log.flush()
    def save(S, name):
        with open(os.path.join(a.outdir, name), 'w') as f:
            f.write(' '.join(map(str, sorted(S))) + '\n')
    S = set(range(len(space.orbits)))
    if a.start:
        S = set(map(int, open(a.start).read().split()))
    nv = lambda S: sum(len(space.orbits[o]) for o in S)
    say('P_%d: %d vertices, %d edges, %d orbits; start %d orbits (%d vertices); G449 = 65 orbits / 449 vertices' % (
        a.t, space.n, len(space.E), len(space.orbits), len(S), nv(S)))
    rng = random.Random(a.seed)
    n_test = 0
    with ProcessPoolExecutor(a.jobs) as pool:
        # phase 1: core iteration
        while True:
            t0 = time.time(); n_test += 1
            verdict, data = test(space, S, pool, work, 't%d' % n_test)
            if verdict != 'UNSAT':
                say('start set is not refuted:', verdict); return
            say('core: %d orbits (%d vertices) -> %d orbits (%d vertices), G449 orbits kept %d, %.0fs' % (
                len(S), nv(S), len(data), nv(data), len(data & space.g449), time.time() - t0))
            if len(data) >= len(S):
                break
            S = data
            save(S, 'P%d-seed%d-best.txt' % (a.t, a.seed))
            if a.threshold:
                break
        if a.threshold:
            # phase 1b (Heule-Przybocki style): keep orbits touched by many cube cores
            freq = {}
            for o in range(len(space.orbits)):
                freq[o] = 0
            for used in test.per_cube:           # vertices of the orbit in the cube's core, summed
                for v in used:
                    freq[space.orbit_of[v]] += 1
            json.dump({str(o): f for o, f in freq.items()}, open(os.path.join(a.outdir, 'P%d-freq-seed%d.json' % (a.t, a.seed)), 'w'))
            hist = sorted(freq.values(), reverse=True)
            say('orbit frequency (core vertices over the 53 cubes, max 371): top %s ... bottom %s' % (hist[:5], hist[-5:]))
            lo, hi = 0, 7 * 53 + 1              # find the largest threshold whose orbit set is still refuted
            best = S
            while hi - lo > 1:
                mid = (lo + hi) // 2
                cand = {o for o, f in freq.items() if f >= mid} | space.fixed
                t0 = time.time(); n_test += 1
                verdict, data = test(space, cand, pool, work, 't%d' % n_test)
                say('threshold %d/371: %d orbits (%d vertices), G449 orbits %d -> %s, %.0fs' % (
                    mid, len(cand), nv(cand), len(cand & space.g449), verdict, time.time() - t0))
                if verdict == 'UNSAT':
                    lo, best = mid, data
                    save(best, 'P%d-seed%d-best.txt' % (a.t, a.seed))
                else:
                    hi = mid
            S = best
            say('threshold phase: %d orbits (%d vertices)' % (len(S), nv(S)))
        # phase 2: greedy single-orbit removal, then core again
        needed = set(space.fixed)
        deadline = time.time() + 3600 * a.greedy_hours
        while time.time() < deadline:
            cand = [o for o in S if o not in needed]
            if not cand:
                break
            o = rng.choice(cand)
            t0 = time.time(); n_test += 1
            verdict, data = test(space, S - {o}, pool, work, 't%d' % n_test)
            if verdict == 'SAT':
                needed.add(o)
                say('  orbit %d needed (S - O is 4-colorable), %.0fs; needed %d / %d' % (o, time.time() - t0, len(needed), len(S)))
            elif verdict == 'UNSAT':
                S = data
                needed &= S
                save(S, 'P%d-seed%d-best.txt' % (a.t, a.seed))
                say('removed orbit %d: core %d orbits (%d vertices), G449 orbits %d, %.0fs' % (
                    o, len(S), nv(S), len(S & space.g449), time.time() - t0))
            else:
                say('check failed on', data); return
        # the final set itself, refuted directly (all 53 cube proofs checked)
        n_test += 1
        verdict, data = test(space, S, pool, work, 't%d' % n_test)
        say('final set refuted directly: %s (core %s orbits)' % (verdict, len(data) if verdict == 'UNSAT' else '-'))
    say('end: %d orbits (%d vertices), needed %d of them; orbits: %s' % (
        len(S), nv(S), len(needed & S), ' '.join(map(str, sorted(S)))))

if __name__ == '__main__':
    main()
