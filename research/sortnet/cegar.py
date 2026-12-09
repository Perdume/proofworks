#!/usr/bin/env python3
"""Counterexample-guided suffix search: add prefix outputs to the SAT instance only when needed.

    python3 research/sortnet/cegar.py PREFIX.txt DEPTH [--enc-flags "..."] [--init 64] [--add 32]
            [--seed 1] [--solver cadical195] [--timeout 0] [--work DIR] [--log L.jsonl] [--out NET.txt]

`sortnet search encode --groups` writes the full CNF plus, for every encoded output vector, the
range of its clauses. This script loads the network-only clauses and `--init` random vectors into
one incremental solver, then repeats: solve; read the suffix off the comparator variables; run it
on every encoded vector; add the clauses of up to `--add` vectors it fails to sort. The loop ends
when a suffix sorts every vector (SAT: the model is decoded and checked over all 2^n inputs by
`sortnet search decode`) or when a subset is already unsatisfiable (UNSAT holds for the full
instance too, since the full CNF contains every subset's clauses).

Each iteration is appended to <work>/<stem>.cegar.jsonl so a long run can be watched.
"""
import argparse, json, os, random, re, subprocess, sys, threading, time
import numpy as np
from pysat.solvers import Solver

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def load(base):
    raw = np.fromfile(base + ".lits", dtype="<i4")
    nvars, ncl = int(raw[0]), int(raw[1])
    lits = raw[2:]
    ends = np.flatnonzero(lits == 0)
    groups, end = [], None
    for line in open(base + ".groups"):
        a, b = line.split()
        if a == "end":
            end = int(b)
        else:
            groups.append((int(a), int(b, 16)))
    assert end == ncl == len(ends), (end, ncl, len(ends))
    n = depth = None
    gmap = []
    for line in open(base + ".map"):
        f = line.split()
        if f[0] == "n":
            n = int(f[1])
        elif f[0] == "depth":
            depth = int(f[1])
        elif f[0] == "g":
            gmap.append((int(f[1]), int(f[2]), int(f[3]), int(f[4])))
    return nvars, lits, ends, groups, n, depth, gmap


def clauses(lits, ends, lo, hi):
    """Clauses lo..hi-1 as lists."""
    start = 0 if lo == 0 else int(ends[lo - 1]) + 1
    seg = lits[start:int(ends[hi - 1]) + 1].tolist() if hi > lo else []
    out, cur = [], []
    for l in seg:
        if l == 0:
            out.append(cur)
            cur = []
        else:
            cur.append(l)
    return out


def suffix_layers(model_true, gmap, depth):
    layers = [[] for _ in range(depth)]
    for k, i, j, v in gmap:
        if v in model_true:
            layers[k].append((i, j))
    return layers


def sorts(v, n, layers):
    w = bin(v).count("1")
    for layer in layers:
        for i, j in layer:
            if (v >> i) & 1 and not (v >> j) & 1:
                v ^= (1 << i) | (1 << j)
    return v == ((1 << w) - 1) << (n - w)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("prefix")
    ap.add_argument("depth", type=int)
    ap.add_argument("--enc-flags", default="")
    ap.add_argument("--init", type=int, default=64)
    ap.add_argument("--add", type=int, default=32)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--solver", default="cadical195")
    ap.add_argument("--timeout", type=float, default=0, help="seconds, 0 = none")
    ap.add_argument("--work", default="/tmp/sortnet-cegar")
    ap.add_argument("--log", default=None)
    ap.add_argument("--out", default=None)
    a = ap.parse_args()

    os.makedirs(a.work, exist_ok=True)
    stem = os.path.splitext(os.path.basename(a.prefix))[0]
    base = os.path.join(a.work, f"{stem}_d{a.depth}_s{a.seed}")
    t0 = time.time()
    enc = subprocess.run([BIN, "search", "encode", a.prefix, "--depth", str(a.depth), "--groups",
                          "--out", base] + a.enc_flags.split(), capture_output=True, text=True)
    if enc.returncode != 0:
        print(enc.stderr, file=sys.stderr)
        sys.exit(2)
    enc_line = enc.stdout.strip()
    print(enc_line, flush=True)
    nvars, lits, ends, groups, n, depth, gmap = load(base)
    starts = [g[0] for g in groups] + [len(ends)]
    vecs = [g[1] for g in groups]
    t_enc = time.time() - t0

    rng = random.Random(a.seed)
    s = Solver(name=a.solver)
    for c in clauses(lits, ends, 0, starts[0]):
        s.add_clause(c)
    added = set()

    def add(idx):
        for gi in idx:
            if gi not in added:
                added.add(gi)
                for c in clauses(lits, ends, starts[gi], starts[gi + 1]):
                    s.add_clause(c)

    add(rng.sample(range(len(vecs)), min(a.init, len(vecs))))
    prog = open(base + ".cegar.jsonl", "a")
    deadline = time.time() + a.timeout if a.timeout > 0 else None
    status, it, t_solve = "TIMEOUT", 0, 0.0
    model_true = None
    while True:
        it += 1
        timer = None
        if deadline is not None:
            left = deadline - time.time()
            if left <= 0:
                break
            timer = threading.Timer(left, s.interrupt)
            timer.start()
        t1 = time.time()
        res = s.solve_limited(expect_interrupt=deadline is not None)
        dt = time.time() - t1
        t_solve += dt
        if timer:
            timer.cancel()
        if res is None:
            break
        if res is False:
            status = "UNSAT"
            prog.write(json.dumps({"it": it, "added": len(added), "solve_s": round(dt, 2), "res": "UNSAT"}) + "\n")
            break
        model_true = set(x for x in s.get_model() if x > 0)
        layers = suffix_layers(model_true, gmap, depth)
        bad = [gi for gi, v in enumerate(vecs) if not sorts(v, n, layers)]
        prog.write(json.dumps({"it": it, "added": len(added), "solve_s": round(dt, 2), "failing": len(bad)}) + "\n")
        prog.flush()
        if not bad:
            status = "SAT"
            break
        add(rng.sample(bad, min(a.add, len(bad))))
    prog.close()

    row = {"prefix": a.prefix, "depth": a.depth, "solver": a.solver, "flags": f"{a.enc_flags} cegar(init={a.init},add={a.add},seed={a.seed})".strip(),
           "status": status, "vars": nvars, "clauses": len(ends), "encode_s": round(t_enc, 2), "load_s": 0.0,
           "solve_s": round(t_solve, 2), "timeout_s": a.timeout, "encode": enc_line,
           "cegar": {"iterations": it, "vectors_added": len(added), "vectors": len(vecs),
                     "init": a.init, "add": a.add, "seed": a.seed},
           "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    if status == "SAT":
        mpath = base + ".model"
        with open(mpath, "w") as f:
            f.write(" ".join(str(x) for x in sorted(model_true)))
        cmd = [BIN, "search", "decode", a.prefix, base + ".map", mpath]
        if a.out:
            cmd += ["--out", a.out]
        dec = subprocess.run(cmd, capture_output=True, text=True)
        print(dec.stdout.strip(), dec.stderr.strip(), flush=True)
        row["decode"] = dec.stdout.strip()
        row["verified"] = dec.returncode == 0
    print(f"{status} iterations={it} vectors={len(added)}/{len(vecs)} solve={t_solve:.1f}s", flush=True)
    if a.log:
        with open(a.log, "a") as f:
            f.write(json.dumps(row) + "\n")
    s.delete()


if __name__ == "__main__":
    main()
