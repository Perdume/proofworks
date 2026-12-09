#!/usr/bin/env python3
"""Markdown table from results/sym{n}.jsonl (and its cube log).

usage: report.py N  -> stdout
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from table import canon, classes  # noqa: E402

NAMES = {
    4: {"00001": "AND4 (at least 4 of 4)", "00010": "exactly 3 of 4 (= exactly 1)",
        "00011": "at least 3 of 4 (= at least 2)", "00100": "exactly 2 of 4 (MOD3 r=2)",
        "00101": "weight in {2,4}", "00110": "weight in {2,3}", "01001": "MOD3 r=1 (= r=0)",
        "01010": "parity", "01110": "not all equal (= NOT MOD4 r=0)"},
    5: {canon("000111"): "majority (at least 3 of 5)", canon("100100"): "MOD3 r=0 (= r=2)",
        canon("010010"): "MOD3 r=1", canon("100010"): "MOD4 r=0", canon("001111"): "at least 2 of 5 (= at least 4)",
        canon("001000"): "exactly 2 of 5 (= exactly 3)", canon("000010"): "exactly 4 of 5 (= exactly 1)",
        canon("000001"): "AND5", canon("010101"): "parity", canon("011110"): "not all equal"},
}
REF = {
    4: {"00011": 7, "01001": 7, "00100": 6, "01110": 5, "00001": 3, "00010": 7, "01010": 3},
    5: {canon("000111"): 9, canon("100100"): 10, canon("010010"): 9, canon("100010"): 9,
        canon("001111"): 10, canon("001000"): 9},
}


def main():
    n = int(sys.argv[1])
    path = os.path.join(HERE, "results", f"sym{n}.jsonl")
    recs = [json.loads(l) for l in open(path)]
    cubelog = path.replace(".jsonl", ".cubes.jsonl")
    pbytes, cpu = {}, {}
    if os.path.exists(cubelog):
        for l in open(cubelog):
            r = json.loads(l)
            k = r["profile"]
            pbytes[k] = pbytes.get(k, 0) + r.get("proof_bytes", 0)
    print(f"| class (weights 0..{n}) | function | size | certified lower bound | status | "
          "LRAT proofs checked | proof bytes | solver CPU s | published |")
    print("|---|---|---|---|---|---|---|---|---|")
    for prof in classes(n):
        rs = [r for r in recs if r["profile"] == prof]
        sat = min((r["s"] for r in rs if r["verdict"] == "SAT"), default=None)
        cert = {r["s"] for r in rs if r["verdict"] == "UNSAT" and r.get("proof")}
        lb = 1
        while lb in cert:
            lb += 1
        nproof = sum(r["UNSAT"] for r in rs if r["verdict"] == "UNSAT" and r.get("proof"))
        c = sum(r.get("cpu", 0) for r in rs)
        status = "EXACT" if sat is not None and lb == sat else "open"
        ref = REF.get(n, {}).get(prof, "")
        print(f"| `{prof}` | {NAMES.get(n, {}).get(prof, '')} | {sat if sat else '?'} | {lb} | {status} | "
              f"{nproof} | {pbytes.get(prof, 0) / 1e6:.0f} MB | {c:.0f} | {ref} |")


if __name__ == "__main__":
    main()
