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


def cubes(n, s, M):
    """List of (block, closed)."""
    levels = canonical_blocks(n, min(M, s))
    out = []
    for m in range(1, min(M, s) + 1):
        closed = m < M or m == s
        for H in levels[m]:
            out.append((H, closed))
    return out


if __name__ == "__main__":
    import sys
    n, M = int(sys.argv[1]), int(sys.argv[2])
    lv = canonical_blocks(n, M)
    for m, L in enumerate(lv):
        print(m, len(L))
