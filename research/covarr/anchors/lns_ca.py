#!/usr/bin/env python3
"""Large-neighbourhood SAT polishing of a covering array (binary or not).

Takes a complete CA certificate with N+1 rows (or more), deletes rows down to
N (weakest first: fewest uniquely covered tuples), then repeatedly frees a
random subset of R rows and asks CaDiCaL to refill them so that together with
the fixed rows every t-tuple is covered. A refill that succeeds is a CA(N).
When a subset is UNSAT, another subset is tried; every `--shake` failures the
current array is perturbed by refilling the subset with the assignment that
covers the most tuples among a few random restarts (greedy).

usage: lns_ca.py CERT.ca N [--free R] [--hours H] [--seed S] [-o OUT.ca]
"""
import argparse
import itertools
import random
import sys
import time

from pysat.card import CardEnc, EncType
from pysat.solvers import Solver

ap = argparse.ArgumentParser()
ap.add_argument("cert")
ap.add_argument("N", type=int)
ap.add_argument("--free", type=int, default=12)
ap.add_argument("--hours", type=float, default=1.0)
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--conflicts", type=int, default=200000, help="conflict budget per refill")
ap.add_argument("-o", "--out")
a = ap.parse_args()
rnd = random.Random(a.seed)

lines = [l.split("#")[0].strip() for l in open(a.cert)]
lines = [l for l in lines if l]
hdr = lines[0].split()
assert hdr[0] == "ca"
n0, t, k = int(hdr[1]), int(hdr[2]), int(hdr[3])
assert hdr[4] != "levels", "uniform arrays only"
v = int(hdr[4])
rows = []
for l in lines[1 : 1 + n0]:
    rows.append([int(ch) for ch in l] if " " not in l else [int(x) for x in l.split()])
sets = list(itertools.combinations(range(k), t))


def coverage(rs):
    """multiset counts per (set, tuple)."""
    cnt = {}
    for r in rs:
        for s in sets:
            key = (s, tuple(r[c] for c in s))
            cnt[key] = cnt.get(key, 0) + 1
    return cnt


def missing(rs):
    have = coverage(rs)
    out = []
    for s in sets:
        for tup in itertools.product(range(v), repeat=t):
            if (s, tup) not in have:
                out.append((s, tup))
    return out


assert not missing(rows), "input is not a covering array"
while len(rows) > a.N:
    cnt = coverage(rows)
    uniq = [sum(1 for s in sets if cnt[(s, tuple(r[c] for c in s))] == 1) for r in rows]
    rows.pop(min(range(len(rows)), key=lambda i: uniq[i]))
print("start: %d rows, %d tuples missing" % (len(rows), len(missing(rows))), flush=True)


def refill(rows, free, target):
    """SAT: values for rows in `free` leaving at most `target` tuples uncovered."""
    fixed = [r for i, r in enumerate(rows) if i not in free]
    need = missing(fixed)
    nv = 0
    cl = []
    x = {}
    for i in free:
        for c in range(k):
            for val in range(v):
                nv += 1
                x[(i, c, val)] = nv
            cl.append([x[(i, c, val)] for val in range(v)])
            for v1 in range(v):
                for v2 in range(v1 + 1, v):
                    cl.append([-x[(i, c, v1)], -x[(i, c, v2)]])
    relax = []
    for s, tup in need:
        ms = []
        for i in free:
            nv += 1
            ms.append(nv)
            for c, val in zip(s, tup):
                cl.append([-nv, x[(i, c, val)]])
        nv += 1
        relax.append(nv)
        cl.append(ms + [nv])
    if relax:
        card = CardEnc.atmost(lits=relax, bound=target, top_id=nv, encoding=EncType.seqcounter)
        cl.extend(card.clauses)
    # rows inside the free block are interchangeable
    sol = Solver(name="cadical195", bootstrap_with=cl)
    sol.conf_budget(a.conflicts)
    res = sol.solve_limited()
    if not res:
        sol.delete()
        return res, len(need)
    m = set(l for l in sol.get_model() if l > 0)
    sol.delete()
    new = [list(r) for r in rows]
    for i in free:
        new[i] = [next(val for val in range(v) if x[(i, c, val)] in m) for c in range(k)]
    return new, len(need)


t_end = time.time() + a.hours * 3600
tries = 0
stats = {"down": 0, "flat": 0, "fail": 0}
cur = len(missing(rows))
while time.time() < t_end:
    tries += 1
    R = min(a.free, len(rows))
    free = set(rnd.sample(range(len(rows)), R))
    target = cur - 1 if cur > 0 else 0
    res, need = refill(rows, free, target)
    if not res:
        # plateau move: same number of uncovered tuples, different rows
        res, need = refill(rows, free, cur)
        if res:
            stats["flat"] += 1
    else:
        stats["down"] += 1
    if not res:
        stats["fail"] += 1
    else:
        rows = res
        cur = len(missing(rows))
    if cur == 0:
        print("FOUND CA(%d;%d,%d,%d) after %d tries %s" % (len(rows), t, k, v, tries, stats), flush=True)
        text = "# lns_ca.py from %s (seed %d, free %d)\nca %d %d %d %d\n" % (a.cert, a.seed, a.free, len(rows), t, k, v)
        text += "".join(("".join(map(str, r)) if v <= 10 else " ".join(map(str, r))) + "\n" for r in rows)
        if a.out:
            open(a.out, "w").write(text)
        else:
            sys.stdout.write(text)
        sys.exit(0)
    if tries % 5 == 0:
        print("tries %d missing %d %s %.0fs" % (tries, cur, stats, time.time() - t_end + a.hours * 3600), flush=True)
print("not found: missing %d %s" % (cur, stats), flush=True)
sys.exit(1)
