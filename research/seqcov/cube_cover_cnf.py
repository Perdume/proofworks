#!/usr/bin/env python3
"""Cover check for a cube split: F plus the negation of every cube.

If F AND (NOT c_1) AND ... AND (NOT c_m) is UNSAT, every model of F lies in
some cube, so "F AND c_i UNSAT for every i" proves F UNSAT. The cubes come
from cube_gen (necessary conditions on where event 0 sits in each row); this
check makes their completeness a solver fact (with its own DRAT proof)
instead of a claim about the generator.

  cube_cover_cnf.py F.cnf CUBES OUT.cnf
"""
import sys


def main():
    cnf, cubes, out = sys.argv[1:4]
    with open(cnf) as f:
        header = f.readline().split()
        nv, nc = int(header[2]), int(header[3])
        body = f.read()
    neg = []
    for line in open(cubes):
        lits = [int(t) for t in line.split()]
        if lits:
            neg.append(" ".join(str(-l) for l in lits) + " 0\n")
    with open(out, "w") as f:
        f.write(f"p cnf {nv} {nc + len(neg)}\n")
        f.write(body)
        f.writelines(neg)
    print(f"{out}: {len(neg)} cube negations added", file=sys.stderr)


if __name__ == "__main__":
    main()
