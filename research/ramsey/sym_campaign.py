#!/usr/bin/env python3
"""Search for (5,5,n)-graphs with a prescribed automorphism of prime order.

For every cycle type (p, k) of a permutation of order p on n vertices (k cycles
of length p, f = n - k p fixed points) this script

1. writes the symmetric Ramsey formula with the Rust generator
   (`ramsey sym-cnf`), optionally with the degree bounds 18..24 (--degree)
   and the symmetry-breaking constraints (--sb);
2. rebuilds the same formula with the independent Python generator in
   sym_cnf_ref.py and checks that the two clause sets are identical;
3. solves it with CaDiCaL 1.9.5 (PySAT), logging a DRAT proof. Run times are
   heavy-tailed in the clause order (the same formula takes 1 s or more than
   10 min), so each attempt shuffles the clauses with a new seed and runs in
   its own process with a limit that doubles every two attempts, until the
   case budget (--timeout) is spent;
4. on UNSAT, checks the proof with `ramsey sym-check`, which rebuilds the
   formula from (n, s, t, p, k, options) itself, so no CNF file is trusted;
   on SAT, decodes the model and checks the graph with `ramsey check`.

One JSON line per case is appended to --out/results.jsonl; proofs go to
--out/proofs/ (xz-compressed). Requires python-sat and xz.

    python3 research/ramsey/sym_campaign.py --n 43 --min-p 11 --timeout 600
    python3 research/ramsey/sym_campaign.py --n 43 --cases 7:4 --degree --sb --timeout 7200
"""
import argparse
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import sym_cnf_ref  # noqa: E402

BIN = os.path.join(ROOT, "target", "release", "ramsey")


def is_prime(p):
    return p >= 2 and all(p % d for d in range(2, int(p ** 0.5) + 1))


def cases(n):
    out = []
    for p in range(n, 1, -1):
        if is_prime(p):
            for k in range(n // p, 0, -1):
                out.append((p, k))
    return out


def parse_dimacs(text):
    nv = None
    cls = []
    cur = []
    for line in text.splitlines():
        if not line or line[0] in "c%":
            continue
        if line[0] == "p":
            nv = int(line.split()[2])
            continue
        for tok in line.split():
            x = int(tok)
            if x == 0:
                cls.append(cur)
                cur = []
            else:
                cur.append(x)
    return nv, cls


def options(degree, sb):
    o = []
    if degree:
        o += ["--degree", "18", "24"]
    if sb == 3:
        o += ["--sb3"]
    elif sb == 2:
        o += ["--sb2"]
    elif sb:
        o += ["--sb"]
    return o


def run_case(n, p, k, degree, sb, timeout, outdir, keep_cnf=False, first_limit=30.0, s=5, t=5, first_seed=1):
    tag = ("" if (s, t) == (5, 5) else f"r{s}{t}_") + f"n{n}_p{p}_k{k}" + ("_deg" if degree else "") + ({2: "_sb2", 3: "_sb3"}.get(sb, "_sb" if sb else ""))
    rec = {"s": s, "t": t, "n": n, "p": p, "k": k, "f": n - k * p, "degree": "18..24" if degree else None, "sb": sb}
    opts = options(degree, sb)
    t0 = time.time()
    dimacs = subprocess.run([BIN, "sym-cnf", str(n), str(s), str(t), str(p), str(k)] + opts,
                            check=True, capture_output=True, text=True).stdout
    nv, cls = parse_dimacs(dimacs)
    rec["vars"] = nv
    rec["clauses"] = len(cls)
    ne, nv2, cls2 = sym_cnf_ref.build(n, p, k, (18, 24) if degree else None, s=s, t=t, sb=sb)
    norm = lambda cs: sorted(tuple(sorted(c)) for c in cs)  # noqa: E731
    rec["generators_agree"] = (nv == nv2 and norm(cls) == norm(cls2))
    rec["orbit_vars"] = ne
    if not rec["generators_agree"]:
        rec["result"] = "GENERATOR-MISMATCH"
        return rec
    del cls, cls2
    cnf_path = os.path.join(outdir, tag + ".cnf")
    with open(cnf_path, "w") as fh:
        fh.write(dimacs)
    os.makedirs(os.path.join(outdir, "proofs"), exist_ok=True)
    ppath = os.path.join(outdir, "proofs", tag + ".drat")
    attempts = []
    deadline = time.time() + timeout
    seed = first_seed - 1
    limit = min(first_limit, timeout)
    result = None
    while time.time() < deadline - 1:
        seed += 1
        lim = min(limit, deadline - time.time())
        t1 = time.time()
        try:
            out = subprocess.run([sys.executable, os.path.abspath(__file__), "--worker", cnf_path, str(seed), ppath],
                                 capture_output=True, text=True, timeout=lim)
            line = (out.stdout.strip().splitlines() or ["ERROR " + out.stderr[-200:]])[-1]
        except subprocess.TimeoutExpired:
            line = "TIMEOUT"
        attempts.append({"seed": seed, "limit_s": round(lim, 1), "s": round(time.time() - t1, 2), "out": line.split()[0]})
        if line.startswith("UNSAT") or line.startswith("SAT"):
            result = line
            break
        if (seed - first_seed + 1) % 2 == 0:
            limit *= 2
    rec["attempts"] = attempts
    if not keep_cnf:
        os.remove(cnf_path)
    if result is None:
        rec["result"] = "TIMEOUT"
        rec["total_s"] = round(time.time() - t0, 2)
        return rec
    rec["seed"] = seed
    rec["solve_s"] = attempts[-1]["s"]
    if result.startswith("SAT"):
        model = [int(x) for x in result.split()[1:]]
        rec["result"] = "SAT"
        ev = sym_cnf_ref.edge_map(n, p, k)
        val = {abs(x): x > 0 for x in model}
        edges = [(u, v) for u in range(n) for v in range(u + 1, n) if val.get(ev[u][v], False)]
        g6 = sym_cnf_ref.to_graph6(n, edges)
        rec["graph6"] = g6
        path = os.path.join(outdir, tag + ".g6")
        with open(path, "w") as fh:
            fh.write(g6 + "\n")
        chk = subprocess.run([BIN, "check", str(s), str(t), path], capture_output=True, text=True)
        rec["check"] = chk.stdout.strip().splitlines()[-1]
        return rec
    rec["result"] = "UNSAT"
    rec["proof_bytes"] = os.path.getsize(ppath)
    t2 = time.time()
    chk = subprocess.run([BIN, "sym-check", str(n), str(s), str(t), str(p), str(k), ppath] + opts,
                         capture_output=True, text=True)
    rec["check_s"] = round(time.time() - t2, 2)
    last = (chk.stdout.strip().splitlines() or ["(no output)"])[-1]
    rec["check"] = last
    rec["verified"] = chk.returncode == 0 and last.startswith("VERIFIED")
    subprocess.run(["xz", "-9", "-f", "-T1", ppath], check=True)
    rec["proof_xz_bytes"] = os.path.getsize(ppath + ".xz")
    rec["total_s"] = round(time.time() - t0, 2)
    return rec


def worker(cnf_path, seed, proof_path):
    """Solve one shuffled copy of the formula; print UNSAT, or SAT and a model."""
    import random
    from pysat.solvers import Solver
    with open(cnf_path) as fh:
        nv, cls = parse_dimacs(fh.read())
    random.Random(seed).shuffle(cls)
    s = Solver(name="cadical195", bootstrap_with=cls, with_proof=True)
    r = s.solve()
    if r:
        print("SAT " + " ".join(str(x) for x in s.get_model()), flush=True)
        return
    with open(proof_path, "w") as fh:
        for line in s.get_proof():
            fh.write(line)
            fh.write("\n")
    print("UNSAT", flush=True)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--worker":
        worker(sys.argv[2], int(sys.argv[3]), sys.argv[4])
        return
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=43)
    ap.add_argument("--s", type=int, default=5)
    ap.add_argument("--t", type=int, default=5)
    ap.add_argument("--cases", default="", help="comma list p:k (default: all)")
    ap.add_argument("--min-p", type=int, default=2)
    ap.add_argument("--max-p", type=int, default=10 ** 9)
    ap.add_argument("--degree", action="store_true", help="add degree bounds 18..24 (needs R(4,5)=25)")
    ap.add_argument("--sb", action="store_true", help="add symmetry breaking (see crates/ramsey/src/cnf.rs)")
    ap.add_argument("--sb2", action="store_true", help="--sb plus cycle sorting")
    ap.add_argument("--sb3", action="store_true", help="--sb2 plus sorting cycles 1.. by their edges to cycle 0")
    ap.add_argument("--timeout", type=float, default=600, help="budget per case, restarts included")
    ap.add_argument("--first-limit", type=float, default=30.0, help="limit of the first attempt")
    ap.add_argument("--out", default=os.path.join(HERE, "sym"))
    ap.add_argument("--keep-cnf", action="store_true")
    ap.add_argument("--first-seed", type=int, default=1, help="shuffle seed of the first attempt (to rebuild a recorded proof)")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    todo = cases(a.n) + [(1, 0)]
    if a.cases:
        # Keep the order given on the command line.
        todo = [tuple(int(x) for x in c.split(":")) for c in a.cases.split(",")]
    if not a.cases:
        todo = [c for c in todo if a.min_p <= c[0] <= a.max_p and c[0] > 1]
    for p, k in todo:
        rec = run_case(a.n, p, k, a.degree, 3 if a.sb3 else (2 if a.sb2 else a.sb), a.timeout, a.out, a.keep_cnf, a.first_limit, a.s, a.t, a.first_seed)
        print(json.dumps(rec), flush=True)
        with open(os.path.join(a.out, "results.jsonl"), "a") as fh:
            fh.write(json.dumps(rec) + "\n")


if __name__ == "__main__":
    main()
