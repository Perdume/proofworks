#!/usr/bin/env python3
"""Decide size(f) <= s for a symmetric f, cube by cube, with LRAT proofs.

usage: run.py N PROFILE S [--depth M] [--jobs J] [--timeout T] [--keep DIR]
                          [--check] [--log FILE]

Every cube is solved by CaDiCaL. UNSAT cubes get an LRAT proof, which is
checked by lrat-check (drat-trim package) when --check is given. A SAT cube
is decoded and the circuit is evaluated on all 2^n rows before it is reported.
One JSON line per cube goes to --log.
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor, as_completed

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from enc import Enc, evaluate, symmetric  # noqa: E402
from cubes import cubes  # noqa: E402

CADICAL = os.environ.get("CADICAL", "cadical")
LRATCHECK = os.environ.get("LRATCHECK", "lrat-check")

_E = None


def ge_budgets(n, s, rsizes):
    """rsizes = (C0, C1): proven lower bounds on size(f|x=0), size(f|x=1),
    the same for every input x because f is symmetric."""
    if not rsizes:
        return None
    return {(x, c): s - rsizes[c] for x in range(n) for c in (0, 1)}


def init(n, prof, s, rsizes=None, ge_mode=1):
    global _E
    _E = Enc(n, symmetric(n, prof), s, ge=ge_budgets(n, s, rsizes), ge_mode=ge_mode)


def solve(idx, block, closed_at, timeout, keep, check, proof=True, stopfile=None):
    E = _E
    if stopfile and os.path.exists(stopfile):
        return {"cube": idx, "block": block, "closed_at": closed_at, "result": "CANCELLED", "secs": 0}
    units = E.cube_units(block, closed_at)
    text = E.dimacs(units)
    sha = hashlib.sha256(text.encode()).hexdigest()
    d = keep or tempfile.mkdtemp(prefix="cube")
    cnf = os.path.join(d, f"cube{idx:05d}.cnf")
    prf = os.path.join(d, f"cube{idx:05d}.lrat")
    with open(cnf, "w") as fh:
        fh.write(text)
    t0 = time.time()
    if proof:
        cmd = [CADICAL, "-q", "--lrat=true", "--binary=false", "-t", str(timeout), cnf, prf]
    else:
        cmd = [CADICAL, "-q", "-t", str(timeout), cnf]
    p = subprocess.run(cmd, capture_output=True, text=True)
    dt = time.time() - t0
    rec = {"cube": idx, "block": block, "closed_at": closed_at, "sha256": sha,
           "vars": E.nv, "clauses": len(E.clauses) + len(units), "secs": round(dt, 2)}
    if p.returncode == 20:
        rec["result"] = "UNSAT"
        if proof:
            rec["proof_bytes"] = os.path.getsize(prf)
        if proof and check:
            t1 = time.time()
            c = subprocess.run([LRATCHECK, cnf, prf], capture_output=True, text=True)
            ok = c.returncode == 0 and "c VERIFIED" in c.stdout.splitlines()
            rec["lrat_check"] = "VERIFIED" if ok else "FAILED: " + c.stdout[-300:]
            rec["check_secs"] = round(time.time() - t1, 2)
    elif p.returncode == 10:
        model = set()
        for line in p.stdout.splitlines():
            if line.startswith("v "):
                model.update(int(x) for x in line[2:].split())
        gates = E.decode(model)
        out = evaluate(E.n, gates, E.f[0])
        rec["result"] = "SAT"
        rec["circuit"] = gates
        rec["circuit_ok"] = out == E.f
    else:
        rec["result"] = "UNKNOWN"
    if not keep:
        for x in (cnf, prf):
            if os.path.exists(x):
                os.remove(x)
        os.rmdir(d)
    elif rec["result"] != "UNSAT":
        if os.path.exists(prf):
            os.remove(prf)
    return rec


def decide(n, profile, s, depth=3, jobs=4, timeout=0, keep=None, check=False,
           log=None, only=None, stop_on_sat=False, echo=True, proof=True, rsizes=None,
           refine=0, ge_mode=1, refine1=None):
    """Run every cube of (n, profile, s). Returns the summary dict."""
    cs = cubes(n, s, depth, refine, refine1)
    idxs = list(range(len(cs))) if only is None else list(only)
    if keep:
        os.makedirs(keep, exist_ok=True)
    logf = open(log, "a") if log else None
    t0 = time.time()
    summary = {"UNSAT": 0, "SAT": 0, "UNKNOWN": 0, "CANCELLED": 0}
    circuit = None
    cpu = 0.0
    with ProcessPoolExecutor(jobs, initializer=init, initargs=(n, profile, s, rsizes, ge_mode)) as ex:
        stopfile = os.path.join(tempfile.gettempdir(), f"pvsnp-stop-{os.getpid()}-{time.time_ns()}")
        futs = [ex.submit(solve, i, cs[i][0], cs[i][1], timeout, keep, check, proof, stopfile)
                for i in idxs]
        for fu in as_completed(futs):
            if fu.cancelled():
                continue
            rec = fu.result()
            rec.update({"n": n, "profile": profile, "s": s, "depth": depth, "refine": refine})
            if ge_mode != 1:
                rec["ge_mode"] = ge_mode
            if refine1 is not None:
                rec["refine1"] = refine1
            if rsizes:
                rec["rsizes"] = list(rsizes)
            summary[rec["result"]] += 1
            cpu += rec["secs"] + rec.get("check_secs", 0)
            rec["proof"] = proof
            if rec["result"] == "UNSAT" and proof and check and rec.get("lrat_check") != "VERIFIED":
                summary["UNKNOWN"] += 1
            if rec["result"] == "SAT":
                if not rec.get("circuit_ok"):
                    raise SystemExit("decoded circuit is wrong: " + json.dumps(rec))
                circuit = rec["circuit"]
            line = json.dumps(rec)
            if logf:
                logf.write(line + "\n")
                logf.flush()
            if echo and (rec["result"] != "UNSAT" or rec["secs"] > 60):
                print(line, flush=True)
            if stop_on_sat and circuit is not None and not summary.get("_stopped"):
                summary["_stopped"] = 1
                open(stopfile, "w").close()
                for g in futs:
                    if g.cancel():
                        summary["CANCELLED"] += 1
                # stop the solvers still running in the workers
                for p in list(getattr(ex, "_processes", {}).values()):
                    subprocess.run(["pkill", "-TERM", "-P", str(p.pid)], capture_output=True)
        # cancelled futures leave workers running only for cubes already started
    wall = time.time() - t0
    if summary.pop("_stopped", None):
        os.remove(stopfile)
    if summary["SAT"]:
        verdict = "SAT"
    elif summary["UNKNOWN"] == 0 and summary["CANCELLED"] == 0 and len(idxs) == len(cs):
        verdict = "UNSAT"
    else:
        verdict = "UNKNOWN"
    res = {"n": n, "profile": profile, "s": s, "depth": depth, "refine": refine, "proof": proof,
           "rsizes": list(rsizes) if rsizes else None, "cubes": len(idxs), **summary,
           "verdict": verdict, "wall": round(wall, 1), "cpu": round(cpu, 1)}
    if ge_mode != 1:
        res["ge_mode"] = ge_mode
    if refine1 is not None:
        res["refine1"] = refine1
    if circuit is not None:
        res["circuit"] = circuit
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("profile")
    ap.add_argument("s", type=int)
    ap.add_argument("--depth", type=int, default=3)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--timeout", type=int, default=0)
    ap.add_argument("--keep")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--log")
    ap.add_argument("--stop-on-sat", action="store_true")
    ap.add_argument("--no-proof", action="store_true")
    ap.add_argument("--refine", type=int, default=0)
    ap.add_argument("--rsizes", help="C0,C1: proven sizes of f|x=0 and f|x=1 (GATE_ELIM.md)")
    ap.add_argument("--only", help="comma list of cube indices")
    ap.add_argument("--ge-mode", type=int, default=1, help="1 or 2 (GATE_ELIM.md)")
    ap.add_argument("--refine1", type=int, help="refine depth for one-gate blocks")
    a = ap.parse_args()
    only = None if not a.only else [int(x) for x in a.only.split(",")]
    res = decide(a.n, a.profile, a.s, a.depth, a.jobs, a.timeout, a.keep, a.check,
                 a.log, only, a.stop_on_sat, proof=not a.no_proof,
                 rsizes=tuple(int(v) for v in a.rsizes.split(",")) if a.rsizes else None,
                 refine=a.refine, ge_mode=a.ge_mode, refine1=a.refine1)
    print(json.dumps(res), flush=True)


if __name__ == "__main__":
    main()
