import sys, time, itertools
from cyclo import Field
F = Field(42)
lines = open(sys.argv[1]).read().split('\n')
hdr = lines[0].split()
print(hdr, 'phi42=', F.phi)
pts, col = [], []
for ln in lines[1:]:
    if not ln.strip():
        continue
    v = list(map(int, ln.split()))
    pts.append(tuple(v[:12])); col.append(v[12])
D = int(hdr[3]); n = len(pts)
fl = [F.to_complex(p, D) for p in pts]
# float prefilter + exact check
edges = []
for i in range(n):
    for j in range(i + 1, n):
        if abs(abs(fl[i] - fl[j]) - 1) < 1e-6:
            e = F.sub(pts[i], pts[j])
            if F.is_int(F.norm2(e), D * D):
                edges.append((i, j))
            else:
                print('float near-miss', i, j)
print('vertices', n, 'edges', len(edges))
assert all(col[i] != col[j] for i, j in edges)
print('5-coloring proper, colors used', sorted(set(col)))
idx = {p: i for i, p in enumerate(pts)}
center = [i for i, p in enumerate(pts) if not any(p)]
print('origin vertex', center)
for k in (6, 2, 1, 3, 7, 14):
    ok = all(F.rot(p, k) in idx for p in pts)
    print('rotation by xi^%d (%.1f deg) preserves vertex set:' % (k, 180 * k / 21), ok)
ok = all(F.conj(p) in idx for p in pts)
print('complex conjugation preserves vertex set:', ok)
# reflections: conj then rotate
for k in range(42):
    if all(F.rot(F.conj(p), k) in idx for p in pts):
        print('reflection conj+rot', k, 'preserves')
