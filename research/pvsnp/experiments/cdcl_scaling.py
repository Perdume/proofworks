#!/usr/bin/env python3
"""Attempt A9 ("P = NP via a SAT solver"): measure CaDiCaL on families with
proven exponential resolution lower bounds. CDCL without restarts-to-ER is
bounded by resolution, so these curves cannot bend down to a polynomial.

  PHP(n): n+1 pigeons, n holes (Haken 1985: resolution size 2^Omega(n))
  Tseitin on a random 3-regular graph with odd charge (Urquhart 1987,
  Ben-Sasson & Wigderson 2001: 2^Omega(n) on expanders)

usage: cdcl_scaling.py [--limit SECONDS]  -> JSON lines on stdout
"""
import argparse
import itertools
import json
import os
import random
import subprocess
import tempfile
import time

CADICAL = os.environ.get("CADICAL", "cadical")


def php(n):
    p = lambda i, j: i * n + j + 1  # pigeon i in hole j
    cl = [[p(i, j) for j in range(n)] for i in range(n + 1)]
    for j in range(n):
        for a, b in itertools.combinations(range(n + 1), 2):
            cl.append([-p(a, j), -p(b, j)])
    return (n + 1) * n, cl


def tseitin(nv, seed):
    rnd = random.Random(seed)
    while True:  # random 3-regular multigraph by pairing, retry until simple
        pts = [v for v in range(nv) for _ in range(3)]
        rnd.shuffle(pts)
        edges = [tuple(sorted(pts[i:i + 2])) for i in range(0, len(pts), 2)]
        if all(a != b for a, b in edges) and len(set(edges)) == len(edges):
            break
    inc = {v: [] for v in range(nv)}
    for e, (a, b) in enumerate(edges):
        inc[a].append(e + 1)
        inc[b].append(e + 1)
    cl = []
    for v in range(nv):
        charge = 1 if v == 0 else 0  # total charge odd -> UNSAT
        xs = inc[v]
        for signs in itertools.product((0, 1), repeat=len(xs)):
            if sum(signs) % 2 != charge:  # forbid assignments with wrong parity
                cl.append([x if s == 0 else -x for x, s in zip(xs, signs)])
    return len(edges), cl


def run(nvars, cl, limit):
    with tempfile.NamedTemporaryFile("w", suffix=".cnf", delete=False) as fh:
        fh.write(f"p cnf {nvars} {len(cl)}\n")
        for c in cl:
            fh.write(" ".join(map(str, c)) + " 0\n")
        path = fh.name
    t0 = time.time()
    p = subprocess.run([CADICAL, "-q", "-t", str(limit), path], capture_output=True, text=True)
    dt = time.time() - t0
    os.remove(path)
    return {20: "UNSAT", 10: "SAT"}.get(p.returncode, "TIMEOUT"), round(dt, 3)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--limit", type=int, default=120)
    a = ap.parse_args()
    for n in range(6, 16):
        nv, cl = php(n)
        r, dt = run(nv, cl, a.limit)
        print(json.dumps({"family": "PHP", "n": n, "vars": nv, "clauses": len(cl), "result": r, "secs": dt}), flush=True)
        if r == "TIMEOUT":
            break
    for nv in range(20, 400, 10):
        times = []
        for seed in range(3):
            v, cl = tseitin(nv, seed)
            r, dt = run(v, cl, a.limit)
            times.append(dt)
            if r == "TIMEOUT":
                break
        print(json.dumps({"family": "Tseitin-3reg", "n": nv, "vars": v, "clauses": len(cl), "result": r,
                          "secs_median": sorted(times)[len(times) // 2], "secs": times}), flush=True)
        if r == "TIMEOUT":
            break


if __name__ == "__main__":
    main()
