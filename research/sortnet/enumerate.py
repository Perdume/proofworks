#!/usr/bin/env python3
"""Collect several solutions of one prefix + SAT suffix instance, each with a different first
suffix layer, to study which layers the solver picks.

    python3 research/sortnet/enumerate.py PREFIX.txt DEPTH --count 10 --out DIR [--enc-flags "..."]

Encodes once (`sortnet search encode`), solves incrementally with CaDiCaL (pysat), and after
each model adds a clause forbidding that exact first suffix layer. Every model is decoded and
checked over all 2^n inputs by `sortnet search decode` and written to DIR/sol<k>.txt; a summary
line per solution gives the outputs after the prefix plus the first suffix layer. Stops at
--count solutions, when the instance becomes UNSAT (all first layers found), or at --timeout.
"""
import argparse, os, re, subprocess, sys, time
import numpy as np
from pysat.solvers import Solver

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("prefix")
    ap.add_argument("depth", type=int)
    ap.add_argument("--count", type=int, default=10)
    ap.add_argument("--out", required=True)
    ap.add_argument("--enc-flags", default="")
    ap.add_argument("--timeout", type=float, default=3600)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    base = os.path.join(a.out, "inst")
    enc = subprocess.run([BIN, "search", "encode", a.prefix, "--depth", str(a.depth), "--out", base]
                         + a.enc_flags.split(), capture_output=True, text=True, check=True)
    print(enc.stdout.strip(), flush=True)
    raw = np.fromfile(base + ".lits", dtype="<i4")
    lits = raw[2:].tolist()
    # first-suffix-layer variables, and for each the comparators (suffix channel order) it stands for
    gmap = [tuple(int(x) for x in l.split()[1:]) for l in open(base + ".map") if l.startswith("g ")]
    perm = [int(x) for x in next(l for l in open(base + ".map") if l.startswith("perm")).split()[1:]]
    first = sorted({v for k, i, j, v in gmap if k == 0})
    cmps = {}
    for k, i, j, v in gmap:
        if k == 0:
            cmps.setdefault(v, []).append((i, j))
    # outputs of the prefix in suffix channel order: a first-layer comparator matters only if it
    # swaps one of them (a never-swapping comparator is the same layer as leaving it out)
    dump = os.path.join(a.out, "outputs.u64")
    subprocess.run([BIN, "search", "dump", "file:" + a.prefix, "--out", dump], check=True, capture_output=True)
    outv = np.fromfile(dump, dtype="<u8")
    pv = np.zeros_like(outv)
    for c, p in enumerate(perm):
        pv |= ((outv >> np.uint64(c)) & np.uint64(1)) << np.uint64(p)

    def swaps(v):
        return any(bool(np.any(((pv >> np.uint64(i)) & np.uint64(1)) & ~((pv >> np.uint64(j)) & np.uint64(1))))
                   for i, j in cmps[v])
    s = Solver(name="cadical195")
    start = 0
    for k, x in enumerate(lits):
        if x == 0:
            s.add_clause(lits[start:k])
            start = k + 1
    del lits, raw
    pdepth = sum(1 for l in open(a.prefix) if l.startswith("["))
    t0 = time.time()
    for k in range(a.count):
        if time.time() - t0 > a.timeout:
            print("timeout", flush=True)
            break
        t1 = time.time()
        if not s.solve():
            print(f"UNSAT after {k} solutions ({time.time() - t1:.1f}s): no other first layer", flush=True)
            break
        model = s.get_model()
        true = {v for v in model if v > 0}
        mfile = os.path.join(a.out, f"sol{k}.model")
        with open(mfile, "w") as f:
            f.write(" ".join(str(v) for v in model if v > 0))
        net = os.path.join(a.out, f"sol{k}.txt")
        dec = subprocess.run([BIN, "search", "decode", a.prefix, base + ".map", mfile, "--out", net],
                             capture_output=True, text=True)
        head = os.path.join(a.out, f"sol{k}_head.txt")
        rows = [l for l in open(net) if l.startswith("[")][: pdepth + 1]
        open(head, "w").writelines(rows)
        o = subprocess.run([BIN, "search", "outputs", head], capture_output=True, text=True).stdout
        outs = re.search(r"outputs=(\d+)", o).group(1)
        print(f"sol{k}: {time.time() - t1:.1f}s outputs_after_first_suffix_layer={outs} "
              f"{dec.stdout.strip().splitlines()[0] if dec.stdout.strip() else dec.stderr.strip()}", flush=True)
        # forbid every first suffix layer that contains this one's swapping comparators
        essential = [v for v in first if v in true and swaps(v)]
        inv = {p: c for c, p in enumerate(perm)}
        layer = sorted((inv[i], inv[j]) for v in essential for i, j in cmps[v])  # prefix labels, min first
        with open(os.path.join(a.out, f"sol{k}_layer.txt"), "w") as f:
            f.write(repr(layer) + "\n")
        print(f"  first suffix layer in prefix channels (min, max): {layer}", flush=True)
        if not essential:
            break
        s.add_clause([-v for v in essential])
    for ext in (".lits",):
        try:
            os.remove(base + ext)
        except OSError:
            pass


if __name__ == "__main__":
    main()
