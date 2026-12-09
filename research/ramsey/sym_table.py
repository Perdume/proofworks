#!/usr/bin/env python3
"""Summarise research/ramsey/sym/results.jsonl as the automorphism table of RESULTS.md.

For every cycle type (p, k) of a prime-order permutation of 43 vertices, the
strongest verified refutation is reported:

  plain    DRAT-verified, formula = "sigma-invariant (5,5,43)-graph" only
  sb       + symmetry breaking (cnf::add_symmetry_breaking)
  sb2      + symmetry breaking with cycle sorting (cnf::add_symmetry_breaking_v2)
  deg      + degree bounds 18..24 (uses R(4,5) = 25)
  deg+sb   both
  F1/F2/F3 the fixed-point lemmas of README.md (F1 uses R(3,5) = 14 only)

Cube-and-conquer refutations (sym/cubes.jsonl, research/ramsey/cube.py) are listed
with their number of cubes and solver CPU time; their certificates are rebuilt from
the recipe in crates/ramsey/certs/cubes/ and checked with `ramsey cube-check`.

    python3 research/ramsey/sym_table.py [--md]
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RANK = {"plain": 0, "sb": 1, "sb2": 1, "sb3": 1, "deg": 2, "deg+sb": 3, "deg+sb2": 3, "deg+sb3": 3}


def is_prime(p):
    return p >= 2 and all(p % d for d in range(2, int(p ** 0.5) + 1))


def lemma(p, f):
    if p >= 5 and f > 26:
        return "F1"
    if p == 3 and f > 28:
        return "F3"
    if p == 2 and f > 37:
        return "F2"
    return None


def main():
    n = 43
    best = {}
    tried = {}
    for line in open(os.path.join(HERE, "sym", "results.jsonl")):
        r = json.loads(line)
        if (r.get("s", 5), r.get("t", 5), r["n"]) != (5, 5, n) or r["p"] < 2:
            continue
        key = (r["p"], r["k"])
        sbname = {True: "sb", 2: "sb2", 3: "sb3"}.get(r.get("sb"), "")
        parts = (["deg"] if r.get("degree") else []) + ([sbname] if sbname else [])
        mode = "+".join(parts) or "plain"
        budget = sum(a["s"] for a in r.get("attempts", []))
        tried.setdefault(key, []).append((mode, r["result"], round(budget)))
        if r["result"] == "UNSAT" and r.get("verified"):
            cur = best.get(key)
            if cur is None or RANK[mode] < RANK[cur[0]] or (RANK[mode] == RANK[cur[0]] and r["solve_s"] < cur[1]):
                best[key] = (mode, r["solve_s"], r.get("check", ""), r.get("proof_xz_bytes"))
    cubes = {}
    cpath = os.path.join(HERE, "sym", "cubes.jsonl")
    for line in (open(cpath) if os.path.exists(cpath) else []):
        r = json.loads(line)
        if (r.get("s", 5), r.get("t", 5), r["n"]) == (5, 5, n) and r.get("verified"):
            sbname = {True: "sb", 2: "sb2", 3: "sb3"}.get(r.get("sb"), "")
            mode = "+".join((["deg"] if r.get("degree") else []) + ([sbname] if sbname else [])) or "plain"
            cubes[(r["p"], r["k"])] = (mode, r)
    rows = []
    for p in range(n, 1, -1):
        if not is_prime(p):
            continue
        for k in range(n // p, 0, -1):
            f = n - k * p
            b = best.get((p, k))
            lem = lemma(p, f)
            c = cubes.get((p, k))
            if b:
                lemmas = b[2].split()[1] if b[2].startswith("VERIFIED") else "?"
                status = f"UNSAT ({b[0]}), {b[1]} s, {lemmas} lemmas"
            elif c:
                mode, r = c
                lemmas = r["check"].split("), ")[1].split()[0]
                status = (f"UNSAT ({mode}, cube-and-conquer: {r['cubes']} cubes, {r['up_cubes']} by propagation), "
                          f"{r['cpu_s']} CPU-s, {lemmas} lemmas")
            elif lem:
                status = "lemma " + lem
            else:
                t = tried.get((p, k))
                status = "open" + (f" (tried: {', '.join(f'{m} {res} {s}s' for m, res, s in t)})" if t else " (not tried)")
            extra = f"; also lemma {lem}" if (b and lem) else ""
            rows.append((p, k, f, status + extra))
    closed = sum(1 for r in rows if not r[3].startswith("open"))
    print(f"| p | k | fixed | status |")
    print("|---|---|---|---|")
    for p, k, f, s in rows:
        print(f"| {p} | {k} | {f} | {s} |")
    print(f"\n{closed} of {len(rows)} cycle types closed.")


if __name__ == "__main__":
    main()
