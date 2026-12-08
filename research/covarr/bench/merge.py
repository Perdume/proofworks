#!/usr/bin/env python3
"""Merges baseline and covarr results into crates/covarr/bench/results.tsv.

usage: merge.py BENCH_DIR CRATE_DIR
Inputs: BENCH_DIR/instances.tsv, BENCH_DIR/results/{rust,py}_baselines.tsv,
BENCH_DIR/../baselines/nist_ipogf.tsv, covarr certificates in
CRATE_DIR/catalog/bench/<id>.ca and constrained outputs CRATE_DIR/bench/constrained/<id>.tsv.
"""
import math
import os
import sys

bench, crate = sys.argv[1], sys.argv[2]
TOOLS = ["IPOG-F", "AETG", "allpairspy", "pict-engine", "lattice-engine", "covarr"]
GATE = ["IPOG-F", "AETG", "allpairspy"]


def parse_levels(s):
    out = []
    for part in s.split():
        v, e = part.split("^")
        out += [int(v)] * int(e)
    return out


nist = {}
for line in open(os.path.join(bench, "..", "baselines", "nist_ipogf.tsv")):
    if line.startswith("t"):
        continue
    t, v, k, n = map(int, line.split())
    nist[(t, v, k)] = n

res = {}
for fn in ["rust_baselines.tsv", "py_baselines.tsv"]:
    p = os.path.join(bench, "results", fn)
    if not os.path.exists(p):
        continue
    for line in open(p):
        f = line.rstrip("\n").split("\t")
        if f[0] == "id" or len(f) < 5:
            continue
        if f[3] == "true":
            res[(f[0], f[1])] = int(f[2])

out = ["id\tt\tlevels\tconstrained\t" + "\t".join(TOOLS) + "\tgate_min\tcovarr/gate_min\tcovarr/lattice"]
ratios = []
for line in open(os.path.join(bench, "instances.tsv")):
    if line.startswith("#") or not line.strip():
        continue
    f = line.rstrip("\n").split("\t")
    iid, t, spec, forb = f[0], int(f[1]), f[2], f[3]
    levels = parse_levels(spec)
    row = {}
    if forb == "-" and len(set(levels)) == 1:
        n = nist.get((t, levels[0], len(levels)))
        if n:
            row["IPOG-F"] = n
    for tool in ["AETG", "allpairspy", "pict-engine", "lattice-engine"]:
        if (iid, tool) in res:
            row[tool] = res[(iid, tool)]
    if forb == "-":
        p = os.path.join(crate, "catalog", "bench", iid + ".ca")
        if os.path.exists(p):
            for l in open(p):
                l = l.split("#")[0].split()
                if l:
                    row["covarr"] = int(l[1])
                    break
    else:
        p = os.path.join(crate, "bench", "constrained", iid + ".tsv")
        if os.path.exists(p):
            row["covarr"] = sum(1 for l in open(p) if l.strip()) - 1
    gate = [row[x] for x in GATE if x in row]
    gmin = min(gate) if gate else None
    cells = [str(row.get(x, "-")) for x in TOOLS]
    r1 = "%.3f" % (row["covarr"] / gmin) if gmin and "covarr" in row else "-"
    r2 = "%.3f" % (row["covarr"] / row["lattice-engine"]) if "covarr" in row and "lattice-engine" in row else "-"
    out.append("\t".join([iid, str(t), spec, "yes" if forb != "-" else "no"] + cells + [str(gmin) if gmin else "-", r1, r2]))
with open(os.path.join(crate, "bench", "results.tsv"), "w") as fo:
    fo.write("\n".join(out) + "\n")
print("\n".join(out))
