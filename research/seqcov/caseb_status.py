#!/usr/bin/env python3
"""Summarize a case-B run: caseb_status.py RUNDIR OUT.tsv

RUNDIR holds b_<i>_<j>.cnf / .cubes and the run_cubes.sh log 'log'. Writes
one line per tight-pair case: cubes, CNF and cube-file hashes (sha256, 16 hex),
cubes refuted with a verified DRAT proof, cubes open, solver + check seconds.
A case is finished when every cube is UNSAT-DRAT-OK.
"""
import glob
import hashlib
import os
import sys


def sha(p):
    return hashlib.sha256(open(p, "rb").read()).hexdigest()[:16]


def main():
    d, out = sys.argv[1], sys.argv[2]
    done = {}
    for line in open(os.path.join(d, "log")):
        f = line.split()
        if len(f) < 4:
            continue
        case = os.path.basename(f[0])[2:-4]
        rec = done.setdefault(case, {})
        secs = float(f[3]) + (float(f[5].split("=")[1]) if len(f) > 5 and f[5].startswith("check=") else 0)
        rec[int(f[1])] = (f[2], secs)
    rows = []
    for cubes in sorted(glob.glob(os.path.join(d, "b_*.cubes"))):
        case = os.path.basename(cubes)[2:-6]
        n = sum(1 for _ in open(cubes))
        if n == 0:
            continue
        rec = done.get(case, {})
        ok = sum(1 for s, _ in rec.values() if s == "UNSAT-DRAT-OK")
        other = sorted({s for s, _ in rec.values() if s != "UNSAT-DRAT-OK"})
        secs = sum(t for _, t in rec.values())
        rows.append((case, n, sha(cubes[:-6] + ".cnf"), sha(cubes), ok, n - ok, round(secs), ",".join(other) or "-"))
    rows.sort(key=lambda r: (r[5] != 0, r[1]))
    with open(out, "w") as f:
        f.write("# case = tight pair (i,j) of SCA(9;3,11) case B; cubes = region cubes (case_b_cubes.py);\n")
        f.write("# refuted = UNSAT with a DRAT proof drat-trim verified; seconds = kissat + drat-trim wall time\n")
        f.write("case\tcubes\tcnf_sha256\tcubes_sha256\trefuted\topen\tseconds\tother_status\n")
        for r in rows:
            f.write("\t".join(map(str, r)) + "\n")
    fin = sum(1 for r in rows if r[5] == 0)
    tot = sum(r[1] for r in rows)
    ref = sum(r[4] for r in rows)
    print(f"{fin} of {len(rows)} cases finished; {ref} of {tot} cubes refuted")


if __name__ == "__main__":
    main()
