# raw2cube.py MAP RAW OUT: cube_gen output (event 0 vs event c, rows 1..N-1) -> DIMACS literals of sca_cnf.py
import json, sys
# raw2cube.py MAP RAW OUT : raw column cubes (element 0 vs element c+1, rows 1..8) -> DIMACS literals
meta = json.load(open(sys.argv[1])); x = meta["x"]
out = open(sys.argv[3], "w")
for line in open(sys.argv[2]):
    toks = [int(t) for t in line.split()]
    lits = []
    for i, t in enumerate(toks):
        R = meta["N"] - 1; c = i // R + 1; r = abs(t)
        var = x[f"{r},0,{c}"]
        lits.append(var if t > 0 else -var)
    out.write(" ".join(map(str, lits)) + "\n")
