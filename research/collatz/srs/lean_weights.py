#!/usr/bin/env python3
"""Integer weights for the Lean proofs in lean/Srscert/Mod16.lean.

For the residue graph of C mod 16 with the avoided classes removed (and the classes of the
isolated expanding cycle excluded), find positive integers w(r) with
    w(r') < 2 w(r)      on every even edge r -> r'   (n -> n/2)
    3 w(r') < w(r)      on every odd edge  r -> r'   (n -> 3n+1)
by a monotone fixpoint (the integer form of Bellman-Ford; it terminates exactly when every
cycle contracts). Then w(n mod 16) * n strictly drops along every edge once n >= N, and the
Lean proof checks n < N directly.

    python3 lean_weights.py 12 14,15     # the weights of w12 in Mod16.lean, N = 13
"""
import sys

K = 16


def succ(r):
    if r % 2 == 0:
        return [(r // 2) % K, (r // 2 + K // 2) % K], "even"
    return [(3 * r + 1) % K], "odd"


def main():
    avoid = {int(x) for x in sys.argv[1].split(",")}
    excl = {int(x) for x in sys.argv[2].split(",")} if len(sys.argv) > 2 else set()
    R = [r for r in range(K) if r not in avoid | excl]
    edges = [(r, s, t) for r in R for s in succ(r)[0] if s in R for t in [succ(r)[1]]]
    w = {r: 1 for r in R}
    while True:
        changed = False
        for r, s, t in edges:
            need = 3 * w[s] + 1 if t == "odd" else w[s] // 2 + 1
            if w[r] < need:
                w[r], changed = need, True
        if not changed:
            break
        if max(w.values()) > 10**9:
            sys.exit("no weights: some cycle does not contract")
    n0 = max([w[s] // (w[r] - 3 * w[s]) + 1 for r, s, t in edges if t == "odd"] + [1])
    print("weights", w)
    print("N", n0)


if __name__ == "__main__":
    main()
