"""Solve the 53 symmetry-reduced cubes of G449 with CaDiCaL (pysat) and keep DRUP proofs.

usage: python3 g449_solve.py G449.k21 WORKDIR [--budget CONFLICTS] [--jobs 4] [--solver cadical195]

For each canonical neighbor word w the formula is base.cnf plus unit clauses
(center color 1, ring colors w); it is written once as WORKDIR/cube-<w>.units and the proof
of its unsatisfiability as WORKDIR/proofs/<w>.drup.gz (DRUP text, gzip level 1).
Results go to WORKDIR/solve.tsv. A cube that hits the conflict budget is recorded as
'unknown' and must be split (g449_split.py).
"""
import argparse, gzip, hashlib, itertools, os, sys, time
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from g449_cubes import setup, cnf, canon

def units_for(c, ring, w):
    return [4 * c + 1] + [4 * v + col for v, col in zip(ring, w)]

def work(args):
    w, units, budget, solver, workdir = args
    from pysat.solvers import Solver
    name = ''.join(map(str, w))
    s = Solver(name=solver, bootstrap_with=BASE + [[u] for u in units], with_proof=True)
    if budget:
        s.conf_budget(budget)
    t = time.time()
    r = s.solve_limited() if budget else s.solve()
    dt = time.time() - t
    conf = s.accum_stats().get('conflicts')
    lines = 0
    digest = ''
    if r is False:
        proof = s.get_proof()
        lines = len(proof)
        h = hashlib.sha256()
        path = os.path.join(workdir, 'proofs', name + '.drup.gz')
        with gzip.open(path + '.tmp', 'wb', compresslevel=1) as f:
            buf = []
            for ln in proof:
                buf.append(ln)
                if len(buf) >= 100000:
                    b = ('\n'.join(buf) + '\n').encode(); f.write(b); h.update(b); buf = []
            if buf:
                b = ('\n'.join(buf) + '\n').encode(); f.write(b); h.update(b)
        os.replace(path + '.tmp', path)
        digest = h.hexdigest()
        del proof
    s.delete()
    status = {False: 'UNSAT', True: 'SAT', None: 'unknown'}[r]
    return name, status, conf, round(dt, 1), lines, digest

def init(base):
    global BASE
    BASE = base

if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('graph'); ap.add_argument('workdir')
    ap.add_argument('--budget', type=int, default=0)
    ap.add_argument('--jobs', type=int, default=4)
    ap.add_argument('--solver', default='cadical195')
    ap.add_argument('--only', default='')
    a = ap.parse_args()
    os.makedirs(os.path.join(a.workdir, 'proofs'), exist_ok=True)
    pts, edges, c, ring = setup(a.graph)
    base = cnf(len(pts), edges)
    words = sorted({canon(w) for w in itertools.product((2, 3, 4), repeat=7)})
    if a.only:
        keep = set(a.only.split(','))
        words = [w for w in words if ''.join(map(str, w)) in keep]
    done = set()
    tsv = os.path.join(a.workdir, 'solve.tsv')
    if os.path.exists(tsv):
        for ln in open(tsv):
            f = ln.split('\t')
            if len(f) > 1 and f[1] == 'UNSAT':
                done.add(f[0])
    jobs = []
    for w in words:
        name = ''.join(map(str, w))
        u = units_for(c, ring, w)
        with open(os.path.join(a.workdir, 'cube-%s.units' % name), 'w') as f:
            f.write(' '.join(map(str, u)) + '\n')
        if name not in done:
            jobs.append((w, u, a.budget, a.solver, a.workdir))
    print('center', c, 'ring', ring, 'cubes', len(words), 'to solve', len(jobs), flush=True)
    with Pool(a.jobs, initializer=init, initargs=(base,)) as p, open(tsv, 'a') as out:
        for row in p.imap_unordered(work, jobs):
            out.write('\t'.join(map(str, row)) + '\n'); out.flush()
            print(*row, flush=True)
