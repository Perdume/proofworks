#!/usr/bin/env python3
"""Quick gate for research/pvsnp/exact (about a minute on 4 vCPU).

 1. cube enumeration: canonical input-gate multigraph counts for n = 6
 2. every circuit stored in results/*.jsonl (n = 4, 5 tables and the n = 6
    upper bound from n6cost.py) is re-evaluated on all 2^n rows
 3. n = 4: every symmetric class is re-solved from scratch; every lower-bound
    cube gets an LRAT proof checked by lrat-check (if installed) AND by the
    independent lratcheck.py; sizes must equal the published SAT-proven values
 4. must-fail controls: a proof with one hint removed and a proof checked
    against a weakened formula must both be rejected by both checkers;
    a wrong circuit must fail evaluation
 5. results/sym5.jsonl (if present): its sizes must agree with the values
    Knuth's exhaustive search gives for the functions that have names
 6. n = 5 spot check: for every class certified EXACT in results/sym5.jsonl,
    two seeded-random cubes at s = size - 1 are rebuilt from scratch; the
    CNF must hash to the sha256 stored in the cube log, and its fresh LRAT
    proof must pass lrat-check and lratcheck.py
"""
import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from cubes import canonical_blocks  # noqa: E402
from enc import Enc, evaluate, symmetric  # noqa: E402
from lratcheck import check as pycheck  # noqa: E402
from table import certified_sizes, classes, read_jsonl, restriction_sizes  # noqa: E402

FAIL = []


def expect(cond, msg):
    print(("ok   " if cond else "FAIL ") + msg, flush=True)
    if not cond:
        FAIL.append(msg)


def canon(prof):
    p = [int(c) for c in prof]
    return "".join(map(str, min(tuple(x ^ c for x in q) for q in (p, p[::-1]) for c in (0, 1))))


# Published exact B2 sizes (n = 4: SAT-proven, bold in alexanderskulikov/boolean-circuits;
# n = 5: Knuth's exhaustive search, as listed there and in Kulikov et al. 2022 for MOD3).
REF = {
    4: {"00011": 7, "01001": 7, "00100": 6, "01110": 5, "00001": 3, "00010": 7, "01010": 3},
    5: {canon("000111"): 9,   # majority = at least 3 of 5
        canon("100100"): 10,  # MOD3 r=0
        canon("010010"): 9,   # MOD3 r=1
        canon("001001"): 10,  # MOD3 r=2
        canon("100010"): 9,   # MOD4 r=0
        canon("001111"): 10,  # at least 2 of 5
        canon("000011"): 10,  # at least 4 of 5
        canon("001000"): 9,   # exactly 2 of 5
        canon("000100"): 9,   # exactly 3 of 5
        },
}


def spot_check_n5(exact5, lratcheck_bin, per_class=2, seed=5):
    import hashlib
    import random
    from cubes import cubes
    from run import decide
    sizes4 = certified_sizes(4)
    stored, runs = {}, {}
    for r in read_jsonl(os.path.join(HERE, "results", "sym5.jsonl")):
        if r["proof"] and r["verdict"] == "UNSAT":
            runs[(r["profile"], r["s"])] = r
    for c in read_jsonl(os.path.join(HERE, "results", "sym5.cubes.jsonl")):
        if c.get("proof") and c.get("lrat_check") == "VERIFIED":
            stored[(c["profile"], c["s"], c["cube"], c.get("refine1"))] = c["sha256"]
    tmp = tempfile.mkdtemp(prefix="pvsnp-verify5-")
    checked = 0
    try:
        for prof, C in sorted(exact5.items()):
            s = C - 1
            if s < 1:
                continue
            run = runs[(prof, s)]
            rs = restriction_sizes(prof, sizes4)
            expect(list(rs) == run["rsizes"], f"n=5 {prof}: budgets from sym4.jsonl = those used")
            cs = cubes(5, s, run["depth"], run["refine"], run.get("refine1"))
            expect(len(cs) == run["cubes"], f"n=5 {prof} s={s}: {len(cs)} cubes, all refuted")
            pick = random.Random(f"{seed}{prof}").sample(range(len(cs)), min(per_class, len(cs)))
            keep = os.path.join(tmp, prof)
            r = decide(5, prof, s, depth=run["depth"], jobs=4, keep=keep, check=bool(lratcheck_bin),
                       echo=False, proof=True, rsizes=rs, refine=run["refine"],
                       refine1=run.get("refine1"), only=pick)
            expect(r["UNSAT"] == len(pick) and r["UNKNOWN"] == 0, f"n=5 {prof} s={s} spot cubes UNSAT")
            for i in pick:
                cnf = os.path.join(keep, f"cube{i:05d}.cnf")
                sha = hashlib.sha256(open(cnf, "rb").read()).hexdigest()
                if stored.get((prof, s, i, run.get("refine1"))) != sha:
                    expect(False, f"n=5 {prof} s={s} cube {i}: CNF hash matches the stored certificate")
                res = pycheck(cnf, cnf[:-4] + ".lrat")
                if res != "VERIFIED":
                    expect(False, f"lratcheck.py n=5 {prof} s={s} cube {i}: {res}")
                checked += 1
            shutil.rmtree(keep, ignore_errors=True)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    expect(checked > 0, f"n=5: {len(exact5)} EXACT classes, {checked} cubes at s = size-1 rebuilt "
           "(hash = stored) and re-proved (lratcheck.py"
           + (" + lrat-check)" if lratcheck_bin else ")"))


def main():
    lratcheck_bin = shutil.which("lrat-check")
    # 1
    lv = canonical_blocks(6, 5)
    expect([len(x) for x in lv] == [1, 1, 3, 8, 21, 52],
           "canonical input-gate blocks on 6 inputs, 0..5 edges = 1,1,3,8,21,52")
    # 2
    n_circ = 0
    for path in sorted(glob.glob(os.path.join(HERE, "results", "*.jsonl"))):
        if path.endswith(".cubes.jsonl"):
            continue
        for line in open(path):
            r = json.loads(line)
            if not r.get("circuit"):
                continue
            f = symmetric(r["n"], r["profile"])
            ok = evaluate(r["n"], r["circuit"], f[0]) == f and len(r["circuit"]) == r["s"]
            n_circ += 1
            if not ok:
                expect(False, f"stored circuit for {r['profile']} size {r['s']}")
    expect(n_circ > 0, f"{n_circ} stored circuits re-evaluated on every row")
    # 3
    from run import decide
    tmp = tempfile.mkdtemp(prefix="pvsnp-verify-")
    try:
        sizes = {}
        nproofs = 0
        for prof in classes(4):
            s = 1
            while True:
                keep = os.path.join(tmp, f"{prof}_{s}")
                r = decide(4, prof, s, depth=min(4, s), jobs=4, keep=keep, check=bool(lratcheck_bin),
                           echo=False, proof=True)
                if r["verdict"] == "SAT":
                    sizes[prof] = s
                    break
                expect(r["verdict"] == "UNSAT", f"n=4 {prof} s={s} decided")
                for cnf in sorted(glob.glob(os.path.join(keep, "*.cnf"))):
                    res = pycheck(cnf, cnf[:-4] + ".lrat")
                    nproofs += 1
                    if res != "VERIFIED":
                        expect(False, f"lratcheck.py {cnf}: {res}")
                s += 1
        expect(nproofs > 0, f"{nproofs} LRAT proofs for n=4 accepted by lratcheck.py"
               + (" and lrat-check" if lratcheck_bin else " (lrat-check not installed)"))
        for prof, want in REF[4].items():
            expect(sizes.get(prof) == want, f"n=4 class {prof}: size {sizes.get(prof)} == published {want}")
        # 4 must-fail controls, on the largest proof we have
        cnfs = sorted(glob.glob(os.path.join(tmp, "*", "*.cnf")), key=os.path.getsize)
        cnf = cnfs[-1]
        prf = cnf[:-4] + ".lrat"
        lines = open(prf).read().split("\n")
        for i, l in enumerate(lines):
            t = l.split()
            if len(t) > 6 and t[1] != "d":
                z = t.index("0", 1)
                if len(t) - z > 3:
                    del t[z + 1]
                    lines[i] = " ".join(t)
                    break
        bad = os.path.join(tmp, "bad.lrat")
        open(bad, "w").write("\n".join(lines))
        expect(pycheck(cnf, bad) != "VERIFIED", "lratcheck.py rejects a proof with one hint removed")
        weak = os.path.join(tmp, "weak.cnf")
        body = open(cnf).read().split("\n")
        hdr = body[0].split()
        # drop the last clause (a cube unit) but keep ids of the others
        clauses = [x for x in body[1:] if x.strip()]
        open(weak, "w").write(f"p cnf {hdr[2]} {len(clauses) - 1}\n" + "\n".join(clauses[:-1]) + "\n")
        expect(pycheck(weak, prf) != "VERIFIED", "lratcheck.py rejects the proof against a weakened formula")
        if lratcheck_bin:
            for f_, p_, what in ((cnf, bad, "a proof with one hint removed"),
                                 (weak, prf, "the proof against a weakened formula")):
                c = subprocess.run([lratcheck_bin, f_, p_], capture_output=True, text=True)
                expect(not (c.returncode == 0 and "c VERIFIED" in c.stdout.splitlines()),
                       f"lrat-check rejects {what}")
        f = symmetric(4, "00100")
        wrong = [(0, 1, 6), (2, 4, 6), (1, 5, 6), (3, 5, 6), (4, 6, 14), (7, 8, 4)]
        expect(evaluate(4, wrong, f[0]) != f, "a circuit with one table changed fails evaluation")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    # 5
    p5 = os.path.join(HERE, "results", "sym5.jsonl")
    if os.path.exists(p5):
        best = {}
        for line in open(p5):
            r = json.loads(line)
            if r["verdict"] == "SAT":
                best[r["profile"]] = min(best.get(r["profile"], 99), r["s"])
        for prof, want in REF[5].items():
            if prof in best:
                expect(best[prof] == want, f"n=5 class {prof}: upper bound {best[prof]} == Knuth {want}")
    # 6
    exact5 = certified_sizes(5)
    if exact5:
        spot_check_n5(exact5, lratcheck_bin)
    print("RESULT:", "FAIL" if FAIL else "PASS")
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
