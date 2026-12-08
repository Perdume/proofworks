#!/usr/bin/env python3
"""Renders crates/covarr/bench/results.tsv as a Markdown table (stdout).

usage: table_md.py results.tsv
"""
import math
import sys

rows = [l.rstrip("\n").split("\t") for l in open(sys.argv[1]) if l.strip()]
head, body = rows[0], rows[1:]
col = {h: i for i, h in enumerate(head)}
tools = ["IPOG-F", "AETG", "allpairspy", "pict-engine", "lattice-engine", "covarr"]
print("| id | t | levels | constrained | " + " | ".join(tools) + " | covarr / best greedy | covarr / lattice |")
print("|" + "---|" * (4 + len(tools) + 2))
for r in body:
    others = [int(r[col[x]]) for x in tools[:-1] if r[col[x]] != "-"]
    cells = [r[col[x]] for x in tools]
    cv = r[col["covarr"]]
    if cv != "-" and others and int(cv) <= min(others):
        cells[-1] = "**%s**" % cv
    print("| %s | %s | %s | %s | %s | %s | %s |" % (r[col["id"]], r[col["t"]], r[col["levels"]], r[col["constrained"]], " | ".join(cells), r[col["covarr/gate_min"]], r[col["covarr/lattice"]]))
