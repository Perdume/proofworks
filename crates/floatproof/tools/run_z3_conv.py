#!/usr/bin/env python3
"""Run z3 on the committed conversion queries (proofs/conv/*.smt2).

    python3 -I tools/run_z3_conv.py proofs/conv              every query: unsat, unsat
    python3 -I tools/run_z3_conv.py proofs/conv --mutants BIN
                                    every injected defect: some query of the mutated
                                    transcription is sat (BIN = the floatproof binary)

Each query has two check-sat: (1) the transcription's result differs from the
SMT-LIB floating-point specification, (2) some operation overflows. Both must
be unsat. Without a z3 binary on PATH the gate prints UNVERIFIED and exits 0
(the case-split certificate is the quick-gate proof; this is the second one).
"""
import concurrent.futures
import os
import shutil
import subprocess
import sys
import tempfile
import time

TIMEOUT = 1800


def z3_version():
    try:
        return subprocess.run(["z3", "--version"], capture_output=True, text=True, timeout=60).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None


def run(path):
    t = time.time()
    try:
        out = subprocess.run(["z3", "-smt2", path], capture_output=True, text=True, timeout=TIMEOUT).stdout
    except subprocess.TimeoutExpired:
        out = "timeout"
    return os.path.basename(path), out.split(), time.time() - t


def order_key(name):
    # cheap ones first: 32-bit arguments and float -> int, then 64, then 128
    wide = ("ti" in name) + ("di" in name) * 0.5
    return (name.startswith("float"), wide, name)


def main():
    args = sys.argv[1:]
    d = args[0] if args else "proofs/conv"
    ver = z3_version()
    if ver is None:
        print("run_z3_conv.py: UNVERIFIED (no z3 on PATH; pip install z3-solver provides one)")
        return 0
    if "--mutants" in args:
        return mutants(args[args.index("--mutants") + 1], ver)
    files = sorted(f for f in os.listdir(d) if f.endswith(".smt2"))
    expected = {}
    with open(os.path.join(d, "z3.txt")) as fh:
        for line in fh:
            if line.startswith("#") or not line.strip():
                continue
            name, *res = line.split()
            expected[name] = res
    bad = 0
    t0 = time.time()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
        results = list(ex.map(run, [os.path.join(d, f) for f in sorted(files, key=order_key, reverse=True)]))
    for name, res, dt in sorted(results, key=lambda r: -r[2]):
        ok = res == ["unsat", "unsat"] and expected.get(name) == res
        bad += not ok
        print("  %-22s %-14s %7.1fs%s" % (name, " ".join(res), dt, "" if ok else "  <-- expected unsat unsat"))
    if set(expected) != set(files):
        print("  z3.txt and the query files list different functions")
        bad += 1
    print("run_z3_conv.py: %s, %d queries, %d not unsat/unsat (%.0fs wall)" % (ver, len(files), bad, time.time() - t0))
    return 0 if bad == 0 else 1


def mutants(binary, ver):
    muts = ["ties-away", "ties-down", "sticky-u128-f64", "sticky-u64-f32", "sticky-u128-f32", "round-bit-u128-f32",
            "exp-off-by-one", "sat-boundary", "nan-saturates", "neg-sat-max", "sign-bit-shift"]
    caught = 0
    t0 = time.time()
    for m in muts:
        tmp = tempfile.mkdtemp(prefix="conv-mut-")
        try:
            r = subprocess.run([binary, "conv-cert", "smt", tmp, m], capture_output=True, text=True)
            if r.returncode != 0:
                print("  mutant %-20s could not generate queries: %s" % (m, r.stderr.strip()))
                continue
            files = sorted(os.listdir(tmp), key=order_key)
            found = None
            # run in parallel batches, stop at the first query that is sat
            with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
                futs = [ex.submit(run, os.path.join(tmp, f)) for f in files]
                for fut in concurrent.futures.as_completed(futs):
                    name, res, dt = fut.result()
                    if "sat" in res:
                        found = (name, res, dt)
                        for g in futs:
                            g.cancel()
                        # stop the queries still running
                        subprocess.run(["pkill", "-f", "z3 -smt2 " + tmp], capture_output=True)
                        break
            if found:
                caught += 1
                print("  mutant %-20s REJECTED: %s %s (%.1fs)" % (m, found[0], " ".join(found[1]), found[2]))
            else:
                print("  mutant %-20s NOT REJECTED" % m)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    print("run_z3_conv.py: %s, %d of %d injected defects rejected by z3 (%.0fs)" % (ver, caught, len(muts), time.time() - t0))
    return 0 if caught == len(muts) else 1


if __name__ == "__main__":
    sys.exit(main())
