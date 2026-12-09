"""Which edges of G449 do the cube refutations actually use?

Reads WORKDIR/cores/<word>.core (1-based CNF clause indices from `unitdist drup --core`).
CNF layout (unitdist cnf): clauses 1..V are "vertex gets a color", then 4 clauses per edge
in sorted edge order (colors 1..4), then the cube's unit clauses.
An edge orbit (under the 7-fold rotation) none of whose 4*7 clauses occurs in any cube core
can be deleted: every cube proof stays valid for the smaller formula, the rotation is still an
automorphism, and the case split still covers every coloring -- except the center-ring edges:
the split itself uses them (ring colors avoid the center's color 1), so the cube units make
their clauses redundant inside every proof without making the edges removable.
"""
import os, sys, glob, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from g449_cubes import load

def main(graph, workdir):
    F, pts, edges = load(graph)
    V = len(pts)
    idx = {p: i for i, p in enumerate(pts)}
    rot = [idx[F.rot(p, 6)] for p in pts]
    eidx = {e: k for k, e in enumerate(edges)}
    used = [0] * len(edges)
    vused = [0] * V
    files = sorted(glob.glob(os.path.join(workdir, 'cores', '*.core')))
    for f in files:
        for ln in open(f):
            c = int(ln)
            if c <= V:
                vused[c - 1] += 1
            elif c <= V + 4 * len(edges):
                used[(c - V - 1) // 4] += 1
    # edge orbits
    seen = set(); orbits = []
    for k, (i, j) in enumerate(edges):
        if k in seen:
            continue
        o = []; a, b = i, j
        while True:
            kk = eidx[(min(a, b), max(a, b))]
            if kk in seen:
                break
            seen.add(kk); o.append(kk)
            a, b = rot[a], rot[b]
        orbits.append(o)
    center = next(i for i, p in enumerate(pts) if not any(p))
    split_edges = [o for o in orbits if any(center in edges[k] for k in o)]
    free = [o for o in orbits if all(used[k] == 0 for k in o) and o not in split_edges]
    print('cores read: %d' % len(files))
    print('edges %d, edge orbits %d (sizes %s)' % (len(edges), len(orbits), sorted({len(o) for o in orbits})))
    print('edges never used: %d (of them %d are the center-ring edges the split relies on)' % (
        sum(1 for u in used if u == 0), sum(1 for o in split_edges for k in o if used[k] == 0)))
    print('removable edge orbits (unused, not center-ring): %d (%d edges)' % (len(free), sum(len(o) for o in free)))
    print('vertices whose color clause is never used: %d' % sum(1 for u in vused if u == 0))
    return edges, free

if __name__ == '__main__':
    edges, free = main(sys.argv[1], sys.argv[2])
    if len(sys.argv) > 3:
        json.dump([[edges[k] for k in o] for o in free], open(sys.argv[3], 'w'))
