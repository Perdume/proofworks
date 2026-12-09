"""Implicit hitting set search for the smallest non-4-colorable rotation-symmetric subgraph.

Universe W = P_t (greedy closure, see closure.py), split into orbits of the 7-fold rotation
(the origin is an orbit of size 1). A candidate is a set S of orbits; its cost is the number
of vertices. Every 4-coloring c of a subgraph G[D] (D a set of orbits) is a *witness*: any
non-4-colorable S must contain an orbit outside D (else c restricted to S is a proper
coloring). The search keeps a list of witness domains D, finds a minimum-cost S hitting all
complements W \\ D (weighted MaxSAT with RC2), and tests S:
  - if G[S] is 4-colorable, the coloring is extended greedily to more orbits and becomes a
    new witness;
  - if G[S] is not 4-colorable, S is optimal within W (its cost is the RC2 optimum).
The RC2 optimum is a rigorous lower bound on the cost of any non-4-colorable symmetric
subgraph of W, given that every stored witness is a proper coloring (they are re-checked
when saved).
"""
import argparse, json, os, random, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from closure import g449_parts, closure, edges_of

def build(t):
    F, pts, edges, U = g449_parts()
    seed = [p for p in pts if any(abs(abs(F.to_complex(p, 49)) - r) < 1e-5 for r in (0.512858, 0.639524))]
    P, s = closure(F, seed, U, t, verbose=False)
    P = P[:s[t]]
    origin = (0,) * 12
    if origin not in set(P):
        P = P + [origin]   # the center is allowed as an element (as in G449)
    E = edges_of(F, P, 49)
    idx = {p: i for i, p in enumerate(P)}
    rot = [idx[F.rot(p, 6)] for p in P]
    orb_of = [-1] * len(P); orbits = []
    for i in range(len(P)):
        if orb_of[i] < 0:
            o = [i]; orb_of[i] = len(orbits); x = rot[i]
            while x != i:
                o.append(x); orb_of[x] = len(orbits); x = rot[x]
            orbits.append(o)
    return F, P, E, orbits, orb_of, pts

class Search:
    def __init__(self, P, E, orbits, orb_of, k=4):
        self.P, self.E, self.orbits, self.orb_of, self.k = P, E, orbits, orb_of, k
        self.n = len(P)
        self.adj = [[] for _ in range(self.n)]
        for i, j in E:
            self.adj[i].append(j); self.adj[j].append(i)
        self.witnesses = []   # list of frozensets of orbit ids (domains)

    def subgraph_cnf(self, verts):
        k = self.k
        vs = sorted(verts); m = {v: i for i, v in enumerate(vs)}
        cl = [[k * m[v] + c for c in range(1, k + 1)] for v in vs]
        for v in vs:
            for u in self.adj[v]:
                if u > v and u in m:
                    for c in range(1, k + 1):
                        cl.append([-(k * m[v] + c), -(k * m[u] + c)])
        return vs, cl

    def color(self, orbit_set, budget, solver='cadical195'):
        from pysat.solvers import Solver
        verts = [v for o in orbit_set for v in self.orbits[o]]
        vs, cl = self.subgraph_cnf(verts)
        s = Solver(name=solver, bootstrap_with=cl)
        s.conf_budget(budget)
        r = s.solve_limited()
        conf = s.accum_stats().get('conflicts')
        col = None
        if r:
            mod = set(x for x in s.get_model() if x > 0)
            col = {v: next(c for c in range(1, self.k + 1) if self.k * i + c in mod) for i, v in enumerate(vs)}
        s.delete()
        return r, conf, col

    def extend(self, col, rng):
        """Greedy: add whole orbits whose vertices can be colored given the current colors."""
        col = dict(col)
        dom = {self.orb_of[v] for v in col}
        rest = [o for o in range(len(self.orbits)) if o not in dom]
        rng.shuffle(rest)
        changed = True
        while changed:
            changed = False
            for o in rest:
                if o in dom:
                    continue
                vs = self.orbits[o]
                # backtracking over the orbit's vertices
                assign = {}
                def bt(i):
                    if i == len(vs):
                        return True
                    v = vs[i]
                    used = {col[u] for u in self.adj[v] if u in col} | {assign[u] for u in self.adj[v] if u in assign}
                    for c in range(1, self.k + 1):
                        if c not in used:
                            assign[v] = c
                            if bt(i + 1):
                                return True
                            del assign[v]
                    return False
                if bt(0):
                    col.update(assign); dom.add(o); changed = True
        return col, frozenset(dom)

    def check_witness(self, col):
        for v in col:
            for u in self.adj[v]:
                if u in col and col[u] == col[v]:
                    return False
        return True

    def add_witness(self, col, rng, tries=3):
        best = None
        for _ in range(tries):
            c2, dom = self.extend(col, rng)
            assert self.check_witness(c2)
            if best is None or len(dom) > len(best[1]):
                best = (c2, dom)
        # keep only maximal domains
        dom = best[1]
        if any(dom <= w for w in self.witnesses):
            return dom, False
        self.witnesses = [w for w in self.witnesses if not w <= dom] + [dom]
        return dom, True

    def min_hitting(self, exclude=()):
        from pysat.formula import WCNF
        from pysat.examples.rc2 import RC2
        no = len(self.orbits)
        w = WCNF()
        allo = set(range(no))
        for d in self.witnesses:
            w.append([o + 1 for o in sorted(allo - d)])
        for s in exclude:
            w.append([-(o + 1) for o in s] + [o + 1 for o in sorted(allo - s)])
        for o in range(no):
            w.append([-(o + 1)], weight=len(self.orbits[o]))
        with RC2(w, solver='g4', adapt=True, exhaust=True, minz=True) as rc2:
            m = rc2.compute()
            if m is None:
                return None, None
            S = frozenset(x - 1 for x in m if x > 0)
            return S, rc2.cost

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--t', type=int, default=27)
    ap.add_argument('--budget', type=int, default=200000)
    ap.add_argument('--iters', type=int, default=100000)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--out', default='/tmp/hnwork/ihs')
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    F, P, E, orbits, orb_of, g449 = build(a.t)
    S0 = Search(P, E, orbits, orb_of)
    idx = {p: i for i, p in enumerate(P)}
    g449_orbits = frozenset(orb_of[idx[p]] for p in g449)
    print('W = P_%d: %d vertices, %d edges, %d orbits; G449 = %d orbits (%d vertices)' % (
        a.t, len(P), len(E), len(orbits), len(g449_orbits), sum(len(orbits[o]) for o in g449_orbits)), flush=True)
    rng = random.Random(a.seed)
    # warm start: colorings of G449 minus each orbit (known 4-colorable)
    hard = []
    log = open(os.path.join(a.out, 'log.tsv'), 'a')
    t0 = time.time()
    for it in range(a.iters):
        S, cost = S0.min_hitting(exclude=hard)
        if S is None:
            print('no more candidates'); break
        r, conf, col = S0.color(S, a.budget)
        status = {True: 'SAT', False: 'UNSAT', None: 'UNKNOWN'}[r]
        info = ''
        if r:
            dom, new = S0.add_witness(col, rng)
            info = 'witness covers %d orbits' % len(dom)
        elif r is None:
            hard.append(S)
            json.dump(sorted(S), open(os.path.join(a.out, 'hard-%d.json' % len(hard)), 'w'))
        else:
            json.dump(sorted(S), open(os.path.join(a.out, 'unsat-cost%d.json' % cost), 'w'))
        line = '%d\t%.0f\t%d\t%d\t%s\t%s\t%s' % (it, time.time() - t0, cost, len(S), status, conf, info)
        print(line, flush=True); log.write(line + '\n'); log.flush()
        if r is False:
            print('FOUND non-4-colorable symmetric subgraph with', cost, 'vertices'); break
        if it % 50 == 0:
            json.dump([sorted(w) for w in S0.witnesses], open(os.path.join(a.out, 'witnesses.json'), 'w'))

if __name__ == '__main__':
    main()
