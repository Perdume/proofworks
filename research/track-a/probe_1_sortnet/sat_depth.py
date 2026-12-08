# Probe 1b: SAT search for the remaining layers of a depth-optimal sorting network after a Green prefix
# (Bundala-Zavodny style encoding). SAT at the optimal depth finds a network, UNSAT one layer lower
# certifies that no network with this prefix exists. Run: python3 sat_depth.py
import itertools, time, sys
from pysat.solvers import Cadical153
from pysat.card import CardEnc
def green(n, layers):                     # hypercube prefix: layer k pairs i with i ^ 2^k
    return [[(i, i ^ (1 << k)) for i in range(n) if i < i ^ (1 << k)] for k in range(layers)]
def outputs(n, prefix):                   # distinct 0-1 vectors after the prefix, minus sorted ones
    S = set()
    for x in range(1 << n):
        v = [(x >> i) & 1 for i in range(n)]
        for L in prefix:
            for a, b in L: v[a], v[b] = v[a] & v[b], v[a] | v[b]
        S.add(tuple(v))
    return [v for v in S if list(v) != sorted(v)]
def solve(n, vecs, d, budget=600):
    cnt = [0]; cl = []
    def new(): cnt[0] += 1; return cnt[0]
    g = {(l, i, j): new() for l in range(d) for i in range(n) for j in range(i + 1, n)}
    for l in range(d):                    # each channel in at most one comparator per layer
        for c in range(n):
            lits = [g[l, min(c, o), max(c, o)] for o in range(n) if o != c]
            enc = CardEnc.atmost(lits, 1, top_id=cnt[0]); cl += enc.clauses; cnt[0] = max(cnt[0], enc.nv)
    use = {(l, c): [g[l, min(c, o), max(c, o)] for o in range(n) if o != c] for l in range(d) for c in range(n)}
    for v in vecs:
        x = [new() for _ in range(n)]
        cl += [[x[c]] if v[c] else [-x[c]] for c in range(n)]
        for l in range(d):
            y = [new() for _ in range(n)]
            for (ll, i, j), s in g.items():
                if ll != l: continue
                cl += [[-s, -y[i], x[i]], [-s, -y[i], x[j]], [-s, y[i], -x[i], -x[j]],
                       [-s, y[j], -x[i]], [-s, y[j], -x[j]], [-s, -y[j], x[i], x[j]]]
            for c in range(n):            # unused channel passes its value through
                cl += [use[l, c] + [-y[c], x[c]], use[l, c] + [y[c], -x[c]]]
            x = y
        w = sum(v); cl += [[x[c]] if c >= n - w else [-x[c]] for c in range(n)]
    s = Cadical153(bootstrap_with=cl); t = time.time(); r = s.solve(); t = time.time() - t
    if r:                                 # decode and re-check the suffix independently on all its inputs
        m = set(s.get_model()); net = [[(i, j) for (ll, i, j), q in g.items() if ll == l and q in m] for l in range(d)]
        assert all(list(u) == sorted(u) for u in [tuple(apply(v, net)) for v in vecs])
    return r, t, cnt[0], len(cl)
def apply(v, layers):
    v = list(v)
    for L in layers:
        for a, b in L: v[a], v[b] = v[a] & v[b], v[a] | v[b]
    return v
for n, pl, opt in [(8, 3, 6), (16, 4, 9)]:
    vecs = outputs(n, green(n, pl))
    for d in (opt - pl, opt - pl - 1):
        r, t, nv, nc = solve(n, vecs, d)
        print(f"n={n} prefix=Green{pl} unsorted_after_prefix={len(vecs)} total_depth={pl+d} "
              f"vars={nv} clauses={nc} -> {'SAT' if r else 'UNSAT'} in {t:.2f}s", flush=True)
# Scale-up estimate for the open case n=32, depth 13 (Green5 prefix: Dedekind M(5)=7581 outputs, 33 sorted)
v32, d32 = 7581 - 33, 13 - 5
print(f"n=32 Green5 estimate: vectors={v32} layers={d32} vars~{d32*496 + v32*32*d32:,} clauses~{v32*d32*(6*496+64):,}")
