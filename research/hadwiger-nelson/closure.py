"""Greedy max-degree closure of unit-distance point sets in Q(zeta_n) (Heule-Przybocki style).

P_0 = seed; P_{t+1} = P_t + every candidate p + u (p in P_t, u in U, not in P_t) that has the
maximum number of U-neighbors in P_t. Points are integer numerator tuples over a common
denominator D. Rotation-invariant seeds and U give rotation-invariant P_t.
"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cyclo import Field

def g449_parts(path=os.path.join(os.path.dirname(os.path.abspath(__file__)), 'data', 'G449.k21')):
    """Unit vector set (closure of G449's edge vectors under xi and conj) and H21 orbits."""
    from g449_cubes import load
    F, pts, edges = load(path)
    U = set()
    for i, j in edges:
        d = F.sub(pts[i], pts[j]); U.add(d); U.add(tuple(-x for x in d))
    Ustar = set()
    for u in U:
        for k in range(42):
            Ustar.add(F.rot(u, k)); Ustar.add(F.rot(F.conj(u), k))
    return F, pts, edges, sorted(Ustar)

def closure(F, seed, U, steps, rule='max', verbose=True):
    P = list(seed); S = set(P)
    sizes = [len(P)]
    for t in range(steps):
        cnt = {}
        for p in P:
            for u in U:
                c = tuple(a + b for a, b in zip(p, u))
                if c not in S:
                    cnt[c] = cnt.get(c, 0) + 1
        if not cnt:
            break
        m = max(cnt.values())
        new = sorted(c for c, k in cnt.items() if k == m)
        P.extend(new); S.update(new)
        sizes.append(len(P))
        if verbose:
            print('step', t + 1, 'max-degree', m, 'added', len(new), 'total', len(P), flush=True)
    return P, sizes

def edges_of(F, P, D):
    """Exact unit-distance edges (float grid pre-filter, exact confirmation)."""
    import math
    fl = [F.to_complex(p, D) for p in P]
    grid = {}
    for i, z in enumerate(fl):
        grid.setdefault((math.floor(z.real), math.floor(z.imag)), []).append(i)
    E = []
    for i, z in enumerate(fl):
        gx, gy = math.floor(z.real), math.floor(z.imag)
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for j in grid.get((gx + dx, gy + dy), ()):
                    if j > i and abs(abs(fl[j] - z) - 1) < 1e-6:
                        if F.is_int(F.norm2(F.sub(P[i], P[j])), D * D):
                            E.append((i, j))
    return E

def colorable(n, E, k, budget=None, solver='cadical195', assumptions=()):
    from pysat.solvers import Solver
    cl = [[k * v + c for c in range(1, k + 1)] for v in range(n)]
    for i, j in E:
        for c in range(1, k + 1):
            cl.append([-(k * i + c), -(k * j + c)])
    s = Solver(name=solver, bootstrap_with=cl)
    if budget:
        s.conf_budget(budget)
        r = s.solve_limited(assumptions=list(assumptions))
    else:
        r = s.solve(assumptions=list(assumptions))
    model = s.get_model() if r else None
    st = s.accum_stats()
    s.delete()
    col = None
    if model:
        pos = set(x for x in model if x > 0)
        col = [next(c for c in range(1, k + 1) if k * v + c in pos) for v in range(n)]
    return r, st.get('conflicts'), col

if __name__ == '__main__':
    F, pts, edges, U = g449_parts()
    print('unit vectors', len(U))
