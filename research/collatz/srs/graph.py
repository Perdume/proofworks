#!/usr/bin/env python3
"""Residue-class transition graphs of the Collatz map C modulo 2^k and a classifier for
"every nonconvergent trajectory meets the class set A (mod 2^k)" statements.

Graph: vertices are residues mod 2^k outside A. An even residue r has the two successors
r/2 and r/2 + 2^(k-1) (weight 1/2); an odd residue r has the one successor 3r+1 mod 2^k
(weight 3). Every infinite path is followed by exactly one 2-adic integer, so the graph is an
exact picture of the 2-adic dynamics that avoid A; refining k never deletes a path.

Classes:
  EASY-CONTRACTING  every cycle has multiplier 3^a/2^b < 1: trajectories avoiding A are bounded,
                    the Prop. 4.7 argument of Yolcu et al. applies.
  EASY-ISOLATED     cycles with multiplier >= 1 exist, but each lies in a strongly connected
                    component that is a single simple cycle; following it forever pins the
                    start to one 2-adic number (a rational), which is not a positive integer
                    cycle other than the trivial one.
  HARD              some strongly connected component has a cycle with multiplier >= 1 and
                    more than one cycle: uncountably many 2-adic itineraries avoid A while
                    growing, and deciding whether a positive integer follows one is a
                    Collatz-type problem.

    python3 graph.py 3            # every single class mod 8
    python3 graph.py 4 --pairs    # single classes and pairs mod 16
"""
import argparse
import itertools
import math
import sys
from fractions import Fraction


# A map is a list of branches (modulus, residue, p, q, s): on n = residue (mod modulus),
# G(n) = (p n + q) / s, with modulus and s powers of two and modulus | 2^k.
MAPS = {
    "C": [(2, 0, 1, 0, 2), (2, 1, 3, 1, 1)],
    "T": [(2, 0, 1, 0, 2), (2, 1, 3, 1, 2)],
    # Yolcu et al. Section 4.4, on odd numbers
    "S": [(4, 3, 3, 1, 2), (8, 1, 3, 1, 4), (8, 5, 1, -1, 4)],
}
DOMAIN = {"C": None, "T": None, "S": 1}  # S lives on odd residues


def succ(r, k, mapname="C"):
    """Successor residues mod 2^k of residue r, with log2 of the branch multiplier."""
    m = 1 << k
    for mod, res, p, q, s in MAPS[mapname]:
        if r % mod == res:
            assert m % mod == 0 and m >= s * mod or s == 1 or m % s == 0
            out = []
            for x in range(s):
                n = r + m * x
                assert (p * n + q) % s == 0
                out.append((((p * n + q) // s) % m, math.log2(p) - math.log2(s)))
            return out
    raise ValueError((r, mapname))


def sccs(nodes, edges):
    index, low, onstack, stack, out = {}, {}, set(), [], []
    counter = [0]

    def strong(v):
        index[v] = low[v] = counter[0]
        counter[0] += 1
        stack.append(v)
        onstack.add(v)
        for w in edges[v]:
            if w not in index:
                strong(w)
                low[v] = min(low[v], low[w])
            elif w in onstack:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            comp = []
            while True:
                w = stack.pop()
                onstack.discard(w)
                comp.append(w)
                if w == v:
                    break
            out.append(comp)

    sys.setrecursionlimit(100000)
    for v in nodes:
        if v not in index:
            strong(v)
    return out


def max_cycle_mean(comp, edges_w):
    """Karp's algorithm: maximum mean weight of a cycle inside comp (weights log2 multiplier:
    odd step log2(3), even step -1). Returns None if comp has no cycle."""
    cs = set(comp)
    n = len(comp)
    idx = {v: i for i, v in enumerate(comp)}
    NEG = float("-inf")
    D = [[NEG] * n for _ in range(n + 1)]
    D[0][0] = 0.0
    has_edge = False
    for kk in range(1, n + 1):
        for v in comp:
            for w, wt in edges_w[v]:
                if w in cs:
                    has_edge = True
                    if D[kk - 1][idx[v]] > NEG:
                        cand = D[kk - 1][idx[v]] + wt
                        if cand > D[kk][idx[w]]:
                            D[kk][idx[w]] = cand
    if not has_edge:
        return None
    best = NEG
    for v in range(n):
        if D[n][v] == NEG:
            continue
        worst = min((D[n][v] - D[kk][v]) / (n - kk) for kk in range(n) if D[kk][v] > NEG)
        best = max(best, worst)
    return best


def classify(k, avoid, mapname="C"):
    m = 1 << k
    avoid = set(avoid)
    dom = DOMAIN[mapname]
    nodes = [r for r in range(m) if r not in avoid and (dom is None or r % 2 == dom)]
    edges = {r: [] for r in nodes}
    edges_w = {r: [] for r in nodes}
    for r in nodes:
        for s, w in succ(r, k, mapname):
            if s in avoid:
                continue
            edges[r].append(s)
            edges_w[r].append((s, w))
    worst = None
    detail = []
    for comp in sccs(nodes, edges):
        mcm = max_cycle_mean(comp, edges_w)
        if mcm is None:
            continue
        cs = set(comp)
        inner = sum(1 for v in comp for w in edges[v] if w in cs)
        simple = inner == len(comp)
        if mcm >= -1e-12:
            tag = "HARD" if not simple else "EASY-ISOLATED"
        else:
            tag = "EASY-CONTRACTING"
        detail.append((tag, sorted(comp), mcm, simple))
        rank = {"EASY-CONTRACTING": 0, "EASY-ISOLATED": 1, "HARD": 2}
        if worst is None or rank[tag] > rank[worst]:
            worst = tag
    return worst or "EASY-CONTRACTING", detail


def two_adic_fixed_point(cycle, k):
    """For a simple cycle of residues, the composed map n -> (3^a n + c)/2^b along it and its
    fixed point c/(2^b - 3^a) (the unique 2-adic number following the cycle forever)."""
    a, c, b = 1, 0, 0  # map n -> (A n + C) / 2^B as numerator form
    A, C, B = 1, 0, 0
    for r in cycle:
        if r % 2 == 0:
            B += 1
        else:
            A, C = 3 * A, 3 * C + (1 << B)
    return Fraction(C, (1 << B) - A), (A, C, B)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("k", type=int)
    ap.add_argument("--pairs", action="store_true")
    ap.add_argument("--detail", action="store_true")
    ap.add_argument("--map", default="C", choices=sorted(MAPS))
    args = ap.parse_args()
    m = 1 << args.k
    if any(b[0] > m for b in MAPS[args.map]):
        raise SystemExit("map %s needs k >= %d" % (args.map, max(b[0] for b in MAPS[args.map]).bit_length() - 1))
    dom = DOMAIN[args.map]
    sets = [(r,) for r in range(m) if dom is None or r % 2 == dom]
    if args.pairs:
        sets += list(itertools.combinations(range(m), 2))
    for A in sets:
        if dom is not None and any(r % 2 != dom for r in A):
            continue
        tag, detail = classify(args.k, A, args.map)
        if args.pairs and len(A) == 2 and tag == "HARD":
            continue
        print("avoid %-10s mod %d: %s" % (",".join(map(str, A)), m, tag))
        if args.detail:
            for t, comp, mcm, simple in detail:
                if t != "EASY-CONTRACTING":
                    print("    %s scc=%s max-mean=%.4f simple=%s" % (t, comp, mcm, simple))


if __name__ == "__main__":
    main()
