"""Young-tableau construction of a selection kernel: median of k sorted columns of height k.

    python3 tableau.py K SECONDS SEED OUT.mm [--random-start]

1. Sort every rank-row across the columns (k sorting networks on k wires). After the
   column sort and this row sort the k x k grid is a Young tableau: element (i, j) has at
   least (i+1)(j+1)-1 elements below it and at least (k-i)(k-j)-1 above it.
2. Keep only the candidates whose rank bounds allow them to be the median m = (k*k-1)/2;
   count the elements that are certainly below. For k=5 that leaves 13 candidates and the
   answer is their median, for k=7 it leaves 29.
3. Feed the candidates to one of Dobbelaere's best median networks on that many inputs
   (data/dobbelaere_median.json) and hill-climb the candidate-to-wire assignment so that
   care-set pruning (dropping every comparator that never swaps on admissible inputs)
   removes as much as possible.

The result is a valid start for resynth.py, which does the real work: from these starts
window resynthesis reaches 86 live ops for 5x5 and 250 for 7x7, far below what it reaches
from the pruned 25/49-input median networks (94 and 282).

--random-start picks a random network and a random initial assignment (multi-start).
"""
import json
import os
import random
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "tools"))
from mmlib import Prog, CareSet  # noqa: E402
from selnet import SORTNETS  # noqa: E402


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 4:
        sys.exit(__doc__)
    k, secs, seed, dst = int(args[0]), float(args[1]), int(args[2]), args[3]
    random_start = "--random-start" in sys.argv
    rng = random.Random(seed)
    n = k * k
    m = (n - 1) // 2
    cs = CareSet(n, (k, k))
    data = json.load(open(os.path.join(HERE, "..", "data", "dobbelaere_median.json")))

    # step 1: rank-row sorts. Registers are column-major (c*k + i); row i is c*k + i over c.
    rows = []
    for i in range(k):
        regs = [c * k + i for c in range(k)]
        for a, b in SORTNETS[k]:
            rows.append((regs[a], regs[b]))
    # step 2: rank bounds. After the row sort, register c*k + i holds tableau cell (i, c).
    below, cand = 0, []
    for i in range(k):
        for c in range(k):
            lo = (i + 1) * (c + 1) - 1
            hi = (k - i) * (k - c) - 1
            if lo > m:
                continue
            if hi > m:
                below += 1
                continue
            cand.append(c * k + i)
    C = len(cand)
    if m - below != C // 2:
        sys.exit(f"unexpected rank structure: {C} candidates, target rank {m - below}")
    nets = data["networks"].get(str(C))
    if not nets:
        sys.exit(f"no median network on {C} inputs in the data file")
    print(f"k={k}: {C} candidates, {below} certainly below the median", flush=True)

    # pre-simulate the row sorts on the care set once
    reg0 = dict(enumerate(cs.inputs))
    kept0 = []
    for a, b in rows:
        x, y = reg0[a], reg0[b]
        if x & ~y == 0:          # never swaps on admissible inputs
            continue
        reg0[a], reg0[b] = x & y, x | y
        kept0.append((a, b, a, b))

    def build(pairs, perm):
        reg = dict(reg0)
        kept = list(kept0)
        wire = [cand[perm[w]] for w in range(C)]
        for a, b in pairs:
            ra, rb = wire[a], wire[b]
            x, y = reg[ra], reg[rb]
            if x & ~y == 0:
                continue
            reg[ra], reg[rb] = x & y, x | y
            kept.append((ra, rb, ra, rb))
        return Prog(n, kept, [wire[C // 2]], pre=(k, k), spec="median").dce()

    chosen = [rng.choice(nets)] if random_start else nets
    best = None
    for net in chosen:
        pairs = [tuple(p) for p in net["pairs"]]
        perm = list(range(C))
        if random_start:
            rng.shuffle(perm)
        cur = build(pairs, perm).live_ops()
        t0 = time.time()
        while time.time() - t0 < secs / len(chosen):
            q = perm[:]
            i, j = rng.randrange(C), rng.randrange(C)
            q[i], q[j] = q[j], q[i]
            v = build(pairs, q).live_ops()
            if v <= cur:
                perm, cur = q, v
        p = build(pairs, perm)
        print(f"net ce={net['ce']} cost={net['cost']}: total live {p.live_ops()}", flush=True)
        if best is None or p.live_ops() < best.live_ops():
            best = p
    if not best.verify(cs):
        sys.exit("internal error: construction does not verify")
    best.name = f"sel{k}x{k}-tableau"
    best.comments = [
        f"tableau.py: rank-row sorts + care-pruned median-{C} network, seed {seed}, "
        f"{secs:g}s{' (random start)' if random_start else ''}"]
    open(dst, "w").write(best.to_text())
    print(f"wrote {dst}: live {best.live_ops()}")


if __name__ == "__main__":
    main()
