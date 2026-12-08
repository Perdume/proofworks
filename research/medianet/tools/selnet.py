"""Constructions of selection programs: median of k sorted columns of height k.

Two families, both pruned by dead-op elimination and checked on every admissible 0-1 input:
  merge  - merge the sorted columns with Batcher odd-even merges along a binary tree
  grid   - sort the rank-rows too (Young-tableau form, classic for 3x3), keep only the
           elements whose rank bounds allow them to be the median, merge those runs
"""
import itertools
from mmlib import Prog, CareSet

SORTNETS = {
    1: [],
    2: [(0, 1)],
    3: [(0, 1), (1, 2), (0, 1)],
    4: [(0, 1), (2, 3), (0, 2), (1, 3), (1, 2)],
    5: [(0, 3), (1, 4), (0, 2), (1, 3), (0, 1), (2, 4), (1, 2), (3, 4), (2, 3)],
    6: [(0, 5), (1, 3), (2, 4), (1, 2), (3, 4), (0, 3), (2, 5), (0, 1), (2, 3), (4, 5), (1, 2), (3, 4)],
    7: [(0, 6), (2, 3), (4, 5), (0, 2), (1, 4), (3, 6), (0, 1), (2, 5), (3, 4), (1, 2), (4, 6), (2, 3), (4, 5),
        (1, 2), (3, 4), (5, 6)],
}


class Builder:
    def __init__(self):
        self.instrs = []

    def cx(self, a, b):
        self.instrs.append((a, b, a, b))

    def oem(self, a, b):
        """Batcher odd-even merge of sorted register lists a and b (any lengths).
        Returns the merged list of registers (in place compare-exchanges)."""
        if not a:
            return list(b)
        if not b:
            return list(a)
        if len(a) == 1 and len(b) == 1:
            self.cx(a[0], b[0])
            return [a[0], b[0]]
        v = self.oem(a[0::2], b[0::2])
        w = self.oem(a[1::2], b[1::2])
        out = [v[0]]
        i = 0
        while i < len(w) and i + 1 < len(v):
            self.cx(w[i], v[i + 1])
            out += [w[i], v[i + 1]]
            i += 1
        out += w[i:] + v[i + 1:]
        return out

    def sort(self, regs):
        for x, y in SORTNETS[len(regs)]:
            self.cx(regs[x], regs[y])


def trees(items):
    """All binary merge trees over a list of leaves (as nested tuples), up to symmetry."""
    if len(items) == 1:
        yield items[0]
        return
    first = items[0]
    rest = items[1:]
    for r in range(0, len(rest)):
        for left_rest in itertools.combinations(rest, r):
            left = (first,) + left_rest
            right = tuple(x for x in rest if x not in left_rest)
            if not right:
                continue
            for lt in trees(list(left)):
                for rt in trees(list(right)):
                    yield (lt, rt)


def merge_tree(k, tree, rank, lists):
    bld = Builder()

    def go(t):
        if isinstance(t, int):
            return lists[t]
        return bld.oem(go(t[0]), go(t[1]))

    merged = go(tree)
    return bld.instrs, merged[rank]


def sel_merge(k, tree):
    n = k * k
    lists = [[c * k + j for j in range(k)] for c in range(k)]
    instrs, out = merge_tree(k, tree, (n - 1) // 2, lists)
    return Prog(n, instrs, [out], f"sel{k}x{k}-merge", (k, k), "median")


def sel_grid(k, tree=None):
    """Sort rank-rows too, prune by rank bounds, merge the surviving runs."""
    n, m = k * k, (k * k - 1) // 2
    bld = Builder()
    # M[c][j]: column c, rank j. Sort each rank-row j across columns.
    for j in range(k):
        bld.sort([c * k + j for c in range(k)])
    # now register c*k+j holds position c (ascending) of rank-row j; both directions sorted
    below = 0
    runs = []
    for j in range(k):
        run = []
        for i in range(k):
            lo = (i + 1) * (j + 1) - 1          # elements known <= it
            hi = (k - i) * (k - j) - 1          # elements known >= it
            if lo > m:
                continue                          # above the median
            if hi > m:
                below += 1
                continue                          # below the median
            run.append(i * k + j)
        if run:
            runs.append(run)
    rank = m - below
    tree = tree or default_tree(len(runs))
    instrs, out = merge_tree(k, tree, rank, runs)
    bld.instrs += instrs
    return Prog(n, bld.instrs, [out], f"sel{k}x{k}-grid", (k, k), "median")


def default_tree(c):
    t = 0
    for i in range(1, c):
        t = (t, i)
    return t


def best(k, limit=20000):
    cands = []
    n = k * k
    care = CareSet(n, (k, k))
    for i, tr in enumerate(trees(list(range(k)))):
        if i >= limit:
            break
        p = sel_merge(k, tr).dce()
        cands.append((p.live_ops(), "merge", tr, p))
    g = sel_grid(k)
    runs = None
    # also try every merge tree on the grid runs
    nruns = sum(1 for _ in range(k))
    for i, tr in enumerate(trees(list(range(k)))):
        if i >= limit:
            break
        try:
            p = sel_grid(k, tr).dce()
        except (IndexError, KeyError):
            continue
        cands.append((p.live_ops(), "grid", tr, p))
    cands.sort(key=lambda x: x[0])
    for live, fam, tr, p in cands[:8]:
        ok = p.verify(care)
        print(f"k={k} {fam:5s} live={live:4d} ok={ok} tree={tr}")
    return [c for c in cands if c[3].verify(care)][0]


if __name__ == "__main__":
    import sys
    for k in map(int, sys.argv[1:] or ["3", "5"]):
        best(k)
