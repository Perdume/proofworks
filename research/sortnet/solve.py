#!/usr/bin/env python3
"""Encode -> SAT -> decode -> exhaustive verify, for one prefix and one suffix depth.

    python3 research/sortnet/solve.py PREFIX.txt DEPTH [--solver cadical195] [--timeout 600]
            [--enc-flags "--both"] [--config "k=v,..."] [--work DIR] [--log results.jsonl] [--out NET.txt]

The CNF is produced by `sortnet search encode` (raw i32 clause file), solved in-process with a
pysat solver (CaDiCaL 1.9.5 by default), and a model is decoded and checked over all 2^n inputs by
`sortnet search decode`. One JSON line per run is appended to the log: the "UNSAT under this
prefix" rows form the negative-result table.
"""
import argparse, json, os, re, subprocess, sys, time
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


def parse_config(spec):
    """"elimreleff=10,phase=0" -> {"elimreleff": 10, "phase": 0} (CaDiCaL options)."""
    out = {}
    for kv in filter(None, spec.split(",")):
        k, v = kv.split("=")
        out[k.strip()] = int(v)
    return out


def worker(base, solver, config=""):
    """Child process: load the raw clause file, solve, write <base>.status (+ <base>.model)."""
    t0 = time.time()
    nvars, ncl, lits, ends = load_lits(base + ".lits")
    s = Solver(name=solver)
    if config:
        s.configure(parse_config(config))
    start = 0
    lst = lits.tolist()
    for e in ends.tolist():
        s.add_clause(lst[start:e])
        start = e + 1
    del lst
    t_load = time.time() - t0
    t1 = time.time()
    res = s.solve()
    t_solve = time.time() - t1
    if res:
        with open(base + ".model", "w") as f:
            f.write(" ".join(str(x) for x in s.get_model() if x > 0))
    with open(base + ".status", "w") as f:
        json.dump({"status": "SAT" if res else "UNSAT", "vars": nvars, "clauses": ncl,
                   "load_s": round(t_load, 2), "solve_s": round(t_solve, 2)}, f)
    s.delete()


def main():
    if len(sys.argv) in (4, 5) and sys.argv[1] == "--worker":
        worker(*sys.argv[2:])
        return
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
    ap.add_argument("--config", default="", help='CaDiCaL options, e.g. "elimreleff=10,stabilizeonly=1"')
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

    # Solve in a child process: pysat holds the GIL inside solve(), so a timer thread cannot
    # interrupt it. The parent kills the child at the deadline instead.
    t1 = time.time()
    status_file = base + ".status"
    for f in (status_file, base + ".model"):
        if os.path.exists(f):
            os.remove(f)
    child = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--worker", base, a.solver]
                             + ([a.config] if a.config else []))
    try:
        child.wait(timeout=a.timeout)
    except subprocess.TimeoutExpired:
        child.kill()
        child.wait()
    t_total = time.time() - t1
    info = {}
    if os.path.exists(status_file):
        info = json.load(open(status_file))
    res = {"SAT": True, "UNSAT": False}.get(info.get("status"), None)
    nvars, ncl = info.get("vars"), info.get("clauses")
    t_load = info.get("load_s", 0.0)
    t_solve = info.get("solve_s", round(t_total - t_load, 2))
    status = {True: "SAT", False: "UNSAT", None: "TIMEOUT"}[res]
    row = {
        "prefix": a.prefix, "depth": a.depth, "solver": a.solver + (f" [{a.config}]" if a.config else ""),
        "flags": a.enc_flags, "status": status,
        "vars": nvars, "clauses": ncl, "encode_s": round(t_enc, 2), "load_s": t_load,
        "solve_s": round(t_solve, 2), "timeout_s": a.timeout, "encode": enc_line,
        "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    if nvars is None:
        m = re.search(r"vars=(\d+) clauses=(\d+)", enc_line)
        row["vars"], row["clauses"] = int(m.group(1)), int(m.group(2))
    if res:
        mpath = base + ".model"
        cmd = [BIN, "search", "decode", a.prefix, base + ".map", mpath]
        if a.out:
            cmd += ["--out", a.out]
        dec = subprocess.run(cmd, capture_output=True, text=True)
        print(dec.stdout.strip(), dec.stderr.strip(), flush=True)
        row["decode"] = dec.stdout.strip()
        row["verified"] = dec.returncode == 0
    print(f"{status} solve={t_solve:.1f}s load={t_load:.1f}s encode={t_enc:.1f}s", flush=True)
    if a.log:
        with open(a.log, "a") as f:
            f.write(json.dumps(row) + "\n")
    for ext in (".lits", ".status"):
        try:
            os.remove(base + ext)
        except OSError:
            pass


if __name__ == "__main__":
    main()
