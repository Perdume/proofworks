"""Independent symmetry-reduced case split for the 4-coloring formula of G449.

Center c (the origin) gets color 1 (color symmetry). Its 7 neighbors form one orbit of the
rotation rho = xi^6; their colors are a word in {2,3,4}^7. Rotations (Z7) and permutations
of {2,3,4} (S3) act on words; one cube per orbit (53 orbits).
"""
import sys, itertools, time, json
from cyclo import Field
from multiprocessing import Pool

def load(path):
    F = Field(42)
    lines = open(path).read().split('\n')
    D = int(lines[0].split()[3])
    pts = []
    for ln in lines[1:]:
        if ln.strip():
            pts.append(tuple(map(int, ln.split()[:12])))
    fl = [F.to_complex(p, D) for p in pts]
    edges = []
    n = len(pts)
    for i in range(n):
        for j in range(i + 1, n):
            if abs(abs(fl[i] - fl[j]) - 1) < 1e-6 and F.is_int(F.norm2(F.sub(pts[i], pts[j])), D * D):
                edges.append((i, j))
    return F, pts, edges

def canon(w):
    best = None
    for r in range(7):
        rw = w[r:] + w[:r]
        for perm in itertools.permutations((2, 3, 4)):
            m = {2: perm[0], 3: perm[1], 4: perm[2]}
            t = tuple(m[x] for x in rw)
            if best is None or t < best:
                best = t
    return best

def setup(path):
    F, pts, edges = load(path)
    idx = {p: i for i, p in enumerate(pts)}
    c = idx[(0,) * 12]
    nb = sorted({j for i, j in edges if i == c} | {i for i, j in edges if j == c})
    u = nb[0]
    ring = [u]
    for k in range(1, 7):
        ring.append(idx[F.rot(pts[ring[-1]], 6)])
    assert sorted(ring) == nb, (ring, nb)
    return pts, edges, c, ring

def cnf(n, edges, k=4):
    cl = [[k * v + c for c in range(1, k + 1)] for v in range(n)]
    for i, j in edges:
        for c in range(1, k + 1):
            cl.append([-(k * i + c), -(k * j + c)])
    return cl

if __name__ == '__main__':
    words = sorted({canon(w) for w in itertools.product((2, 3, 4), repeat=7)})
    print(len(words), 'canonical neighbor words')
