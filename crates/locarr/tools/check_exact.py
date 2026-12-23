#!/usr/bin/env python3
"""Gate for exact (non-existence) claims in catalog/exact/claims.tsv.

Each line: k  N  result  cnf_sha256  solver  seconds  proof_bytes  proof_sha256  checked
  "result" is UNSAT: no binary (1bar,2)-LA with N rows and k columns exists.

Quick mode: regenerate the CNF with research/locarr/encode_la.py k N and compare its
SHA-256 with the recorded one (the claim is about exactly that formula).
--solve: also solve it again with kissat (writing a DRAT proof) and check the proof
with drat-trim. Tools are taken from $KISSAT / $DRAT_TRIM, else /tmp/kissat/build/kissat
and /tmp/drat-trim/drat-trim (research/medianet/tools/build_solvers.sh builds both).

A claim whose solver column is "cubes=<record>" was proved by cube and conquer on the
--minrow formula (research/locarr/RESULTS.md section 5 gives the normal form that makes it
equivalent): its cnf_sha256 is that of encode_la.py k N --minrow, and the record (a
research/locarr/check_cubes.py file, path relative to the repository root) must have the
same k, N and base hash and pass check_cubes.py with no open cube and with an LRAT-verified
proof that the cubes cover every case. --solve re-solves the cover and five cubes of the
record (check_cubes.py --solve 5) instead of the whole formula.

usage: check_exact.py claims.tsv encode_la.py [--solve]
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import time


def check_cube_claim(k, n, result, sha, record, encoder, cnf, solve):
    """A cube-and-conquer claim: minrow formula hash, record header, no open cube, cover proved."""
    subprocess.run([sys.executable, encoder, str(k), str(n), "--minrow", "-o", cnf], check=True)
    got = hashlib.sha256(open(cnf, "rb").read()).hexdigest()
    os.remove(cnf)
    if result != "UNSAT" or got != sha:
        print(f"FAIL k={k} N={n}: minrow CNF hash {got[:16]} != recorded {sha[:16]} (or result {result})")
        return 1
    head = {}
    for line in open(record, encoding="utf-8"):
        if line.startswith("#") and "=" in line:
            key, val = line[1:].split("=", 1)
            head[key.strip()] = val.strip()
    if head.get("k") != str(k) or head.get("N") != str(n) or head.get("base_minrow_sha256") != sha:
        print(f"FAIL k={k} N={n}: the header of {record} is for another formula")
        return 1
    checker = os.path.join(os.path.dirname(os.path.abspath(encoder)), "check_cubes.py")
    out = subprocess.run([sys.executable, checker, record] + (["--solve", "5"] if solve else []),
                         capture_output=True, text=True)
    # closed cubes refute only the cases they list; the cover proof says that there is no other case
    needed = [" open: 0 of ", "cover proof: UNSAT, LRAT verified"]
    if out.returncode != 0 or any(s not in out.stdout for s in needed):
        print(out.stdout + out.stderr)
        print(f"FAIL k={k} N={n}: the cube record is not a proof: it needs every cube closed and the cover verified")
        return 1
    how = "cover and 5 cubes re-solved, LRAT re-checked" if solve else "every cube closed, cover proof on record"
    print(f"ok   k={k} N={n} {result}: minrow CNF {sha[:16]} matches; cube record: {how}")
    return 0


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
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(encoder))))
    for r in rows:
        k, n, result, sha = int(r[0]), int(r[1]), r[2], r[3]
        cnf = os.path.join(tmp, f"k{k}n{n}.cnf")
        if r[4].startswith("cubes="):
            fail += check_cube_claim(k, n, result, sha, os.path.join(root, r[4][len("cubes="):]),
                                     encoder, cnf, solve)
            continue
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
