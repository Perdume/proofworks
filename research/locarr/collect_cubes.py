#!/usr/bin/env python3
"""Merges run_cubes.sh result files into one record that check_cubes.py re-checks.

run_cubes.sh numbers cubes by their line in DIR/cubes.txt, and a run may use a filtered
list; this maps every result back to the canonical cubes.py numbering by its columns.

usage: collect_cubes.py k N OUT.tsv DIR:SPLIT:BASE [DIR:SPLIT:BASE ...] [--cover FILE]
  SPLIT d2 or d3, BASE plain or minrow; --cover FILE: one line "result solve_s proof_bytes
  proof_sha256 check check_s cnf_sha256" for the cover formula of the depth-3 split.
"""
import hashlib
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
import cubes as cubemod  # noqa: E402


def colstr(cols):
    return " ".join("".join(map(str, c)) for c in cols)


def main():
    k, N, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
    args = sys.argv[4:]
    cover = None
    if "--cover" in args:
        j = args.index("--cover")
        cover = open(args[j + 1]).read().split()
        args = args[:j] + args[j + 2 :]
    lists = {d: cubemod.cubes(k, N, d) for d in (2, 3)}
    index = {d: {colstr(c): i for i, c in enumerate(lists[d])} for d in (2, 3)}
    head = [f"# k = {k}", f"# N = {N}"]
    for name, flag in (("plain", []), ("minrow", ["--minrow"])):
        p = f"/tmp/collect-{os.getpid()}.cnf"
        subprocess.run([sys.executable, os.path.join(here, "encode_la.py"), str(k), str(N), "-o", p] + flag, check=True)
        head.append(f"# base_{name}_sha256 = " + hashlib.sha256(open(p, "rb").read()).hexdigest())
        os.remove(p)
    for d in (2, 3):
        txt = "".join(f"{i} {colstr(c)}\n" for i, c in enumerate(lists[d])).encode()
        head.append(f"# cubes_d{d} = {len(lists[d])}")
        head.append(f"# cubes_d{d}_sha256 = " + hashlib.sha256(txt).hexdigest())
    rows = {}
    for spec in args:
        d, split, base = spec.split(":")
        depth = int(split[1])
        for line in open(os.path.join(d, "results.tsv")):
            r = line.rstrip("\n").split("\t")
            i = index[depth][r[1]]
            key = (split, i)
            new = [split, str(i), r[1], base] + r[2:]
            # keep the first UNSAT result per cube (a later duplicate would be a re-run)
            if key not in rows or (rows[key][4] != "UNSATISFIABLE" and r[2] == "UNSATISFIABLE"):
                rows[key] = new
    with open(out, "w") as f:
        f.write("\n".join(head) + "\n")
        f.write("split\tindex\tcols\tbase\tresult\tsolve_s\tproof_bytes\tproof_sha256\tcheck\tcheck_s\tcnf_sha256\n")
        if cover:
            f.write("\t".join(["cover", "-", "-", "plain"] + cover) + "\n")
        for key in sorted(rows, key=lambda x: (x[0], x[1])):
            f.write("\t".join(rows[key]) + "\n")
    print(f"{len(rows)} results written to {out}")


if __name__ == "__main__":
    main()
