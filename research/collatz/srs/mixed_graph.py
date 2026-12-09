#!/usr/bin/env python3
"""Does ternary information help? Residue graph of C modulo M = 2^k * 3^j.

For the $500 Conjecture 4.14 (every nonconvergent trajectory meets {5,7} mod 8), the 2-adic
graph has one strongly connected component (SCC) that holds both the trivial cycle
(4 -> 2 -> 1) and the expanding cycle of the negative integer -20 (product 9/8). This script
refines the residues to mod 2^k * 3^j and reports, for each refinement, whether the vertex of
-20 still sits in an SCC with branching (more than one cycle). If it does, the pinning
argument of the graph prover cannot apply, and Lemma 1 of ATTEMPTS.md rules out a potential.

    python3 mixed_graph.py            # table for k = 3..7, j = 0..4
"""
import sys


def build(k, j, avoid, amod):
    m = (1 << k) * 3 ** j
    nodes = [r for r in range(m) if r % amod not in avoid]
    keep = set(nodes)
    edges = {}
    for r in nodes:
        if r % 2 == 0:
            out = {((r + m * x) // 2) % m for x in (0, 1)}
        else:
            out = {(3 * r + 1) % m}
        edges[r] = [w for w in out if w in keep]
    return m, nodes, edges


def scc_of(v, nodes, edges):
    """SCC containing v: forward reach intersect backward reach."""
    fwd, stack = {v}, [v]
    while stack:
        u = stack.pop()
        for w in edges[u]:
            if w not in fwd:
                fwd.add(w)
                stack.append(w)
    rev = {u: [] for u in nodes}
    for u in nodes:
        for w in edges[u]:
            rev[w].append(u)
    bwd, stack = {v}, [v]
    while stack:
        u = stack.pop()
        for w in rev[u]:
            if w not in bwd:
                bwd.add(w)
                stack.append(w)
    return fwd & bwd


def main():
    avoid, amod = {5, 7}, 8
    print("k j  modulus  |SCC(-20)|  branching  contains 4 (trivial cycle)")
    for k in range(3, 8):
        for j in range(0, 5):
            m, nodes, edges = build(k, j, avoid, amod)
            v = (-20) % m
            comp = scc_of(v, nodes, edges)
            branching = any(sum(1 for w in edges[u] if w in comp) > 1 for u in comp)
            print(f"{k} {j} {m:8d} {len(comp):10d}  {str(branching):9s}  {4 % m in comp}")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
