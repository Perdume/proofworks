#!/usr/bin/env python3
"""Encode -> SAT -> decode -> exhaustive verify, for one prefix and one suffix depth.

    python3 research/sortnet/solve.py PREFIX.txt DEPTH [--solver cadical195] [--timeout 600]
            [--enc-flags "--both"] [--work DIR] [--log results.jsonl] [--out NET.txt]

The CNF is produced by `sortnet search encode` (raw i32 clause file), solved in-process with a
pysat solver (CaDiCaL 1.9.5 by default), and a model is decoded and checked over all 2^n inputs by
`sortnet search decode`. One JSON line per run is appended to the log: the "UNSAT under this
prefix" rows form the negative-result table.
"""
import argparse, json, os, subprocess, sys, threading, time
import numpy as np
from pysat.solvers import Solver

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def load_lits(path):
    raw = np.fromfile(path, dtype="<i4")
    nvars, ncl = int(raw[0]), int(raw[1])
    lits = raw[2:]
    ends = np.flatnonzero(lits == 0)
    return nvars, ncl, lits, ends


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("prefix")
    ap.add_argument("depth", type=int)
    ap.add_argument("--solver", default="cadical195")
    ap.add_argument("--timeout", type=float, default=600)
    ap.add_argument("--enc-flags", default="")
    ap.add_argument("--work", default="/tmp/sortnet-work")
    ap.add_argument("--log", default=None)
    ap.add_argument("--out", default=None)
    ap.add_argument("--tag", default="")
    a = ap.parse_args()

    os.makedirs(a.work, exist_ok=True)
    stem = os.path.splitext(os.path.basename(a.prefix))[0]
    base = os.path.join(a.work, f"{stem}_d{a.depth}{a.tag}")
    t0 = time.time()
    enc = subprocess.run([BIN, "search", "encode", a.prefix, "--depth", str(a.depth), "--out", base]
                         + a.enc_flags.split(), capture_output=True, text=True)
    if enc.returncode != 0:
        print(enc.stderr, file=sys.stderr)
        sys.exit(2)
    enc_line = enc.stdout.strip()
    print(enc_line, flush=True)
    t_enc = time.time() - t0

    nvars, ncl, lits, ends = load_lits(base + ".lits")
    t1 = time.time()
    s = Solver(name=a.solver)
    start = 0
    lst = lits.tolist()
    for e in ends.tolist():
        s.add_clause(lst[start:e])
        start = e + 1
    del lst
    t_load = time.time() - t1

    timer = threading.Timer(a.timeout, s.interrupt)
    timer.start()
    t2 = time.time()
    res = s.solve_limited(expect_interrupt=True)
    t_solve = time.time() - t2
    timer.cancel()
    status = {True: "SAT", False: "UNSAT", None: "TIMEOUT"}[res]
    row = {
        "prefix": a.prefix, "depth": a.depth, "solver": a.solver, "flags": a.enc_flags, "status": status,
        "vars": nvars, "clauses": ncl, "encode_s": round(t_enc, 2), "load_s": round(t_load, 2),
        "solve_s": round(t_solve, 2), "timeout_s": a.timeout, "encode": enc_line,
        "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    if res:
        model = s.get_model()
        mpath = base + ".model"
        with open(mpath, "w") as f:
            f.write(" ".join(str(x) for x in model if x > 0))
        cmd = [BIN, "search", "decode", a.prefix, base + ".map", mpath]
        if a.out:
            cmd += ["--out", a.out]
        dec = subprocess.run(cmd, capture_output=True, text=True)
        print(dec.stdout.strip(), dec.stderr.strip(), flush=True)
        row["decode"] = dec.stdout.strip()
        row["verified"] = dec.returncode == 0
    s.delete()
    print(f"{status} solve={t_solve:.1f}s load={t_load:.1f}s encode={t_enc:.1f}s", flush=True)
    if a.log:
        with open(a.log, "a") as f:
            f.write(json.dumps(row) + "\n")
    for ext in (".lits",):
        try:
            os.remove(base + ext)
        except OSError:
            pass


if __name__ == "__main__":
    main()
