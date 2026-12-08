# Probe 1c: how far does a Green-5 prefix + greedy 6th layer shrink the 0-1 state space for n=32?
# (Wang 2025 used reflection-symmetric 5-layer prefixes + greedy layer 6 + SAT for layers 7-13 to get n=28.)
import numpy as np, time
def monotone(k):                          # all monotone Boolean functions on k vars as 2^k-bit truth tables
    if k == 0: return [0, 1]
    sub = monotone(k - 1); h = 1 << (k - 1)
    return [f0 | (f1 << h) for f0 in sub for f1 in sub if f0 & ~f1 == 0]
t = time.time()
V = np.array(monotone(5), dtype=np.uint64)          # Green filter outputs on 32 channels (Dedekind M(5))
def apply(V, a, b):                                 # comparator: min -> channel a, max -> channel b
    m = ((V >> np.uint64(a)) & ~(V >> np.uint64(b))) & np.uint64(1)
    return V ^ (m << np.uint64(a)) ^ (m << np.uint64(b))
def sorted_mask(V):                                 # vectors already sorted (0s low, 1s high)
    w = np.array([bin(int(x)).count("1") for x in V]); return (V == ((np.uint64(2**32 - 1) >> (32 - w).astype(np.uint64)) << (32 - w).astype(np.uint64))) | (w == 0)
print(f"Green5 prefix: {len(V)} distinct outputs ({(~sorted_mask(V)).sum()} unsorted), built in {time.time()-t:.2f}s")
used, layer = set(), []
while True:
    best = None
    for a in range(32):
        for b in range(a + 1, 32):
            if a in used or b in used: continue
            n = np.unique(apply(V, a, b)).size
            if n < len(V) and (best is None or n < best[0]): best = (n, a, b)
    if best is None: break
    V = np.unique(apply(V, best[1], best[2])); used |= {best[1], best[2]}; layer.append(best[1:])
print(f"greedy layer 6: {len(layer)} comparators {layer}")
uns = int((~sorted_mask(V)).sum()); print(f"after layer 6: {len(V)} distinct outputs ({uns} unsorted) in {time.time()-t:.1f}s")
print(f"SAT instance for layers 7..13 (7 layers): vars~{7*496 + uns*32*7:,} clauses~{uns*7*(6*496+64):,}")
