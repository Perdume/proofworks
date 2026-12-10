#!/usr/bin/env python3
"""Gate for exact (non-existence) claims in catalog/exact/claims.tsv.

Each line: k  N  result  cnf_sha256  solver  seconds  proof_bytes  proof_sha256  checked
  "result" is UNSAT: no binary (1bar,2)-LA with N rows and k columns exists.

Quick mode: regenerate the CNF with research/locarr/encode_la.py k N and compare its
SHA-256 with the recorded one (the claim is about exactly that formula).
--solve: also solve it again with kissat (writing a DRAT proof) and check the proof
with drat-trim. Tools are taken from $KISSAT / $DRAT_TRIM, else /tmp/kissat/build/kissat
and /tmp/drat-trim/drat-trim (research/medianet/tools/build_solvers.sh builds both).

usage: check_exact.py claims.tsv encode_la.py [--solve]
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import time


def main():
    claims, encoder = sys.argv[1], sys.argv[2]
    solve = "--solve" in sys.argv[3:]
    kissat = os.environ.get("KISSAT", "/tmp/kissat/build/kissat")
    drat = os.environ.get("DRAT_TRIM", "/tmp/drat-trim/drat-trim")
    rows = []
    for line in open(claims, encoding="utf-8"):
        if not line.strip() or line.startswith("#") or line.startswith("k\t"):
            continue
        rows.append(line.rstrip("\n").split("\t"))
    fail = 0
    tmp = tempfile.mkdtemp(prefix="locarr-exact-")
    for r in rows:
        k, n, result, sha = int(r[0]), int(r[1]), r[2], r[3]
        cnf = os.path.join(tmp, f"k{k}n{n}.cnf")
        subprocess.run([sys.executable, encoder, str(k), str(n), "-o", cnf], check=True)
        got = hashlib.sha256(open(cnf, "rb").read()).hexdigest()
        if got != sha:
            print(f"FAIL k={k} N={n}: CNF hash {got[:16]} != recorded {sha[:16]}")
            fail += 1
            continue
        line = f"ok   k={k} N={n} {result}: CNF {sha[:16]} matches"
        if solve:
            if result != "UNSAT":
                print(f"FAIL k={k} N={n}: unknown result {result}")
                fail += 1
                continue
            proof = os.path.join(tmp, f"k{k}n{n}.drat")
            t0 = time.time()
            out = subprocess.run([kissat, "-q", cnf, proof], capture_output=True, text=True)
            t1 = time.time()
            if "s UNSATISFIABLE" not in out.stdout:
                print(f"FAIL k={k} N={n}: kissat says {out.stdout.strip()[:80]}")
                fail += 1
                continue
            chk = subprocess.run([drat, cnf, proof, "-t", "100000"], capture_output=True, text=True)
            t2 = time.time()
            if "s VERIFIED" not in chk.stdout:
                print(f"FAIL k={k} N={n}: drat-trim did not verify the proof")
                fail += 1
                continue
            line += f"; kissat UNSAT in {t1 - t0:.0f}s, drat-trim VERIFIED in {t2 - t1:.0f}s"
            os.remove(proof)
        os.remove(cnf)
        print(line)
    if fail:
        sys.exit(1)
    print(f"gate: {len(rows)} exact claims {'re-solved and proof-checked' if solve else 'match their CNF hashes'}")


if __name__ == "__main__":
    main()
