#!/usr/bin/env python3
"""careprune: turn a known median network for k*k inputs into a selection kernel for
k sorted columns (`pre cols k k`).

Prepending "sort every column" to a median network, the network's own comparators that
never swap on column-sorted inputs are identities and can be deleted. Which ones survive
depends on how the window positions are assigned to the network's input wires, so this
hill-climbs over that assignment, scoring by live min/max ops after pruning.

usage: careprune.py K SECONDS SEED OUT.mm
"""
import json, os, random, sys, time

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "tools"))
from mmlib import Prog, CareSet  # noqa: E402

DATA = os.path.join(os.path.dirname(__file__), "..", "data", "dobbelaere_median.json")


def evaluate(cs, n, pairs, perm):
    reg = [cs.inputs[perm[i]] for i in range(n)]
    kept = []
    for a, b in pairs:
        x, y = reg[a], reg[b]
        if x & ~y == 0:          # wire a <= wire b on every admissible input: identity
            continue
        reg[a], reg[b] = x & y, x | y
        kept.append((a, b))
    p = Prog(n, [(a, b, a, b) for a, b in kept], [n // 2], spec="median")
    return p.live_ops(), kept


def main():
    k, secs, seed, out = int(sys.argv[1]), float(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    n = k * k
    rng = random.Random(seed)
    cs = CareSet(n, (k, k))
    nets = json.load(open(DATA))["networks"][str(n)]
    best = None
    for net in nets:
        pairs = [tuple(p) for p in net["pairs"]]
        perm = list(range(n))
        cur, _ = evaluate(cs, n, pairs, perm)
        t0 = time.time()
        while time.time() - t0 < secs / len(nets):
            q = perm[:]
            i, j = rng.randrange(n), rng.randrange(n)
            q[i], q[j] = q[j], q[i]
            v, _ = evaluate(cs, n, pairs, q)
            if v <= cur:
                perm, cur = q, v
        v, kept = evaluate(cs, n, pairs, perm)
        print(f"source ce={net['ce']} cost={net['cost']}: pruned live={v} ce={len(kept)}", flush=True)
        if best is None or v < best[0]:
            best = (v, kept, perm, net)
    v, kept, perm, net = best
    # rename wires so that network input wire w reads window input perm[w]
    # (registers 0..n-1 of the kernel are the window inputs in column-major order)
    wire = {w: perm[w] for w in range(n)}
    instrs = []
    for a, b in kept:
        instrs.append((wire[a], wire[b], wire[a], wire[b]))
    p = Prog(n, instrs, [wire[n // 2]], f"sel{k}x{k}-careprune", (k, k), "median",
             [f"Median of {k} sorted columns of height {k} (column-major, each column ascending).",
              f"careprune.py: Dobbelaere median network ({net['ce']} CE, cost {net['cost']}) with every",
              "comparator that never swaps on column-sorted inputs removed; window-to-wire assignment",
              f"hill-climbed for {secs:.0f}s, seed {seed}."]).dce()
    assert p.verify(), "pruned kernel failed verification"
    open(out, "w").write(p.to_text())
    print(f"wrote {out}: live={p.live_ops()}")


if __name__ == "__main__":
    main()
