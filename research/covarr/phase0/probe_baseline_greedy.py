# Probe D1c: greedy baselines (allpairspy = AETG-style pairwise, + own AETG t-wise greedy) on the same instances.
import itertools, random, sys, time
from allpairspy import AllPairs
def missing(rows, t, k, v):  # independent t-wise coverage checker
    miss = 0
    for cols in itertools.combinations(range(k), t):
        seen = {tuple(r[c] for c in cols) for r in rows}
        miss += v**t - len(seen)
    return miss
def aetg(t, k, v, cands=50, seed=1):  # AETG/PICT-like: add the candidate row covering most uncovered t-tuples
    rnd = random.Random(seed); sets = list(itertools.combinations(range(k), t))
    unc = {(s, tup) for s in sets for tup in itertools.product(range(v), repeat=t)}; rows = []
    while unc:
        s0, tup0 = next(iter(unc)); best, bg = None, -1
        for _ in range(cands):
            r = [rnd.randrange(v) for _ in range(k)]
            for c, x in zip(s0, tup0): r[c] = x
            for c in rnd.sample(range(k), k):  # greedy per-column value improvement
                if c in s0: continue
                sc = [sum((s, tuple(x if cc == c else r[cc] for cc in s)) in unc for s in sets if c in s) for x in range(v)]
                r[c] = max(range(v), key=lambda x: sc[x])
            g = sum((s, tuple(r[c] for c in s)) in unc for s in sets)
            if g > bg: best, bg = r, g
        rows.append(best); unc -= {(s, tuple(best[c] for c in s)) for s in sets}
    return rows
for t, k, v in [(2, 13, 3), (2, 20, 3), (2, 50, 3), (3, 12, 3), (3, 16, 2), (3, 20, 2), (4, 13, 2)]:
    out = [f"CA(t={t},k={k},v={v})"]
    if t == 2:
        t0 = time.time(); rows = [list(p) for p in AllPairs([list(range(v))] * k)]
        out.append(f"allpairspy N={len(rows)} miss={missing(rows, t, k, v)} {time.time()-t0:.2f}s")
    t0 = time.time(); rows = aetg(t, k, v, cands=20 if t > 2 else 50)
    out.append(f"AETG-greedy N={len(rows)} miss={missing(rows, t, k, v)} {time.time()-t0:.1f}s")
    print(" | ".join(out), flush=True)
