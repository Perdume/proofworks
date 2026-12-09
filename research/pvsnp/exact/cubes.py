#!/usr/bin/env python3
"""Input-gate blocks up to relabelling of the inputs (normal form N5).

In the canonical gate order (NORMAL_FORM.md, greedy order) every gate that
reads two primary inputs comes before every other gate, because its pair
(k, j) has k < n while every other pair has k >= n. That block is a multigraph
on the n inputs (parallel edges = same pair, different tables; at most 5).

For a symmetric f any relabelling of the inputs keeps the circuit correct, so
we may relabel to make the block's sorted pair list lexicographically least.
The least list's first M pairs are themselves a least list (proof in
NORMAL_FORM.md), so the cubes are:
  * every canonical block with m < M edges, closed (gate m reads a gate wire)
  * every canonical prefix with M edges, open.
"""
import itertools

MAXMULT = 5  # normal non-degenerate tables


def key(e):
    j, k = e
    return (k, j)


def relabel(H, p):
    out = []
    for j, k in H:
        a, b = p[j], p[k]
        out.append((a, b) if a < b else (b, a))
    out.sort(key=key)
    return out


def is_canonical(H, n, perms):
    L = [key(e) for e in H]
    for p in perms:
        R = [key(e) for e in relabel(H, p)]
        if R < L:
            return False
    return True


def canonical_blocks(n, M):
    """levels[m] = list of canonical sorted pair lists with m edges, m<=M."""
    perms = list(itertools.permutations(range(n)))
    pairs = sorted(((j, k) for k in range(n) for j in range(k)), key=key)
    levels = [[[]]]
    for m in range(1, M + 1):
        nxt = []
        for H in levels[-1]:
            last = key(H[-1]) if H else (-1, -1)
            for e in pairs:
                if key(e) < last:
                    continue
                if H.count(e) >= MAXMULT:
                    continue
                H2 = H + [e]
                if is_canonical(H2, n, perms):
                    nxt.append(H2)
        levels.append(nxt)
    return levels


def block_automorphisms(n, H, perms):
    """Input permutations fixing the pair list H (as a sorted list)."""
    L = [key(e) for e in H]
    return [p for p in perms if [key(e) for e in relabel(H, p)] == L]


def orbit_min(n, H, pair, auts):
    """N6 filter for the first gate after a closed, parallel-free block H:
    its pair must be lexicographically least (key (k, j)) in its orbit under
    Aut(H) acting on inputs and, through the sorted block, on block wires."""
    m = len(H)
    idx = {e: i for i, e in enumerate(H)}
    for p in auts:
        def img(w):
            if w < n:
                return p[w]
            if w < n + m:
                a, b = H[w - n]
                a, b = p[a], p[b]
                return n + idx[(a, b) if a < b else (b, a)]
            return w
        a, b = img(pair[0]), img(pair[1])
        q = (a, b) if a < b else (b, a)
        if key(q) < key(pair):
            return False
    return True


def cubes(n, s, M, refine=0, refine1=None):
    """List of (pairs, closed_at). pairs fixes the first len(pairs) gates;
    closed_at = m means gate m (if not fixed) reads a gate wire.
    refine > 0 splits each closed cube on the pairs of the next `refine`
    gates (exhaustive, so always sound), with the N6 orbit filter on the
    first of them when the block has no parallel edges. refine1, if given,
    replaces refine for blocks of a single gate (m = 1), which hold the
    hardest cubes."""
    levels = canonical_blocks(n, min(M, s))
    perms = list(itertools.permutations(range(n)))
    out = []
    for m in range(1, min(M, s) + 1):
        closed = m < M or m == s
        for H in levels[m]:
            if not closed or refine == 0 or m >= s:
                out.append((list(H), m if closed else None))
                continue
            auts = block_automorphisms(n, H, perms) if len(set(H)) == len(H) else None
            frontier = [list(H)]
            depth = refine1 if (m == 1 and refine1 is not None) else refine
            for lev in range(min(depth, s - m)):
                g = m + lev
                nxt = []
                for P in frontier:
                    last = key(P[-1])
                    for k in range(n, n + g):
                        for j in range(k):
                            pr = (j, k)
                            if key(pr) < last:
                                continue
                            if lev == 0 and auts is not None and not orbit_min(n, H, pr, auts):
                                continue
                            nxt.append(P + [pr])
                frontier = nxt
            for P in frontier:
                out.append((P, m))
    return out


if __name__ == "__main__":
    import sys
    n, M = int(sys.argv[1]), int(sys.argv[2])
    lv = canonical_blocks(n, M)
    for m, L in enumerate(lv):
        print(m, len(L))
