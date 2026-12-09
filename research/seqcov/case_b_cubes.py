#!/usr/bin/env python3
"""Region cubes for case B of SCA(9; 3, v): a pair (i, j) is tight.

Case B canonical form (sca_cnf.py --tight I J --tight-first): row 0 is the
identity, i before j in exactly rows 0, 1, 2 (the minority rows), rows 3..8
lex sorted. In the minority rows every other event c must sit once before i
(B), once between (M) and once after j (A): ordered triples (c,i,j),
(i,c,j), (i,j,c) need three distinct rows with i before j. Row 0 fixes c's
region there; a cube says which of the two other regions c takes in row 1
(row 2 gets the last one).

Reductions (each keeps at least one representative of every solution):
  * swapping rows 1 and 2 flips every choice: the smallest c takes option 0;
  * row 0 and the orientation (reversing every row and renaming e -> v-1-e
    keeps the problem) are chosen so that |B_0| = i is the smallest of the
    six region sizes |B_r|, |A_r| of the minority rows: |B_1|, |B_2|,
    |A_1|, |A_2| >= i and |A_0| = v-1-j >= i, so i <= 3 and j <= v-1-i.

  case_b_cubes.py MAP I J OUT     # writes one cube per line (DIMACS lits)
"""
import json
import sys


def main():
    meta = json.load(open(sys.argv[1]))
    i, j = int(sys.argv[2]), int(sys.argv[3])
    v = meta["v"]
    X = meta["x"]

    def before(r, a, b):
        return X[f"{r},{a},{b}"] if a < b else -X[f"{r},{b},{a}"]

    others = [c for c in range(v) if c not in (i, j)]
    region0 = {c: ("B" if c < i else "M" if c < j else "A") for c in others}
    rest = {"B": ("M", "A"), "M": ("B", "A"), "A": ("B", "M")}

    def lits(r, c, reg):
        if reg == "B":
            return [before(r, c, i)]
        if reg == "M":
            return [before(r, i, c), before(r, c, j)]
        return [before(r, j, c)]

    n = 0
    with open(sys.argv[4], "w") as f:
        for mask in range(1 << len(others)):
            if mask & 1:
                continue  # row 1 <-> row 2 swap
            reg1, reg2 = {}, {}
            for k, c in enumerate(others):
                o = (mask >> k) & 1
                reg1[c], reg2[c] = rest[region0[c]][o], rest[region0[c]][1 - o]
            nb1 = sum(1 for c in others if reg1[c] == "B")
            nb2 = sum(1 for c in others if reg2[c] == "B")
            na1 = sum(1 for c in others if reg1[c] == "A")
            na2 = sum(1 for c in others if reg2[c] == "A")
            if min(nb1, nb2, na1, na2) < i:
                continue
            cube = []
            for c in others:
                cube += lits(1, c, reg1[c]) + lits(2, c, reg2[c])
            f.write(" ".join(map(str, cube)) + "\n")
            n += 1
    print(f"(i,j)=({i},{j}): {n} cubes", file=sys.stderr)


if __name__ == "__main__":
    main()
