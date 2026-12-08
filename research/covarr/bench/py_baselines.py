#!/usr/bin/env python3
"""Python baselines on bench/instances.tsv: allpairspy (pairwise only) and the
Phase 0 AETG-style greedy (any strength, no constraints). Every result is
checked by an independent coverage counter. Output TSV: id tool rows valid seconds.

usage: py_baselines.py instances.tsv [timeout_seconds_per_run]
"""
import itertools
import multiprocessing as mp
import random
import sys
import time


def parse_levels(s):
    out = []
    for part in s.split():
        v, e = part.split("^")
        out += [int(v)] * int(e)
    return out


def read_instances(path):
    insts = []
    for line in open(path):
        if line.startswith("#") or not line.strip():
            continue
        f = line.rstrip("\n").split("\t")
        forb = []
        if f[3] != "-":
            for c in f[3].split(";"):
                forb.append([tuple(int(x) for x in a.split("=")) for a in c.split("&")])
        insts.append((f[0], int(f[1]), parse_levels(f[2]), forb))
    return insts


def missing(rows, t, levels):
    k = len(levels)
    cols = [tuple(r[c] for r in rows) for c in range(k)]
    miss = 0
    for s in itertools.combinations(range(k), t):
        need = 1
        for c in s:
            need *= levels[c]
        miss += need - len(set(zip(*(cols[c] for c in s))))
    return miss


def aetg(t, levels, cands, seed=1):
    """Phase 0 probe AETG greedy, generalized to mixed levels."""
    k = len(levels)
    rnd = random.Random(seed)
    sets = list(itertools.combinations(range(k), t))
    unc = set()
    for s in sets:
        for tup in itertools.product(*(range(levels[c]) for c in s)):
            unc.add((s, tup))
    by_col = [[s for s in sets if c in s] for c in range(k)]
    rows = []
    while unc:
        s0, tup0 = next(iter(unc))
        best, bg = None, -1
        for _ in range(cands):
            r = [rnd.randrange(levels[c]) for c in range(k)]
            for c, x in zip(s0, tup0):
                r[c] = x
            for c in rnd.sample(range(k), k):
                if c in s0:
                    continue
                sc = []
                for x in range(levels[c]):
                    r[c] = x
                    sc.append(sum((s, tuple(r[cc] for cc in s)) in unc for s in by_col[c]))
                r[c] = max(range(levels[c]), key=lambda x: sc[x])
            g = sum((s, tuple(r[c] for c in s)) in unc for s in sets)
            if g > bg:
                best, bg = list(r), g
        rows.append(best)
        unc -= {(s, tuple(best[c] for c in s)) for s in sets}
    return rows


def run_one(args):
    tool, (iid, t, levels, forb) = args
    t0 = time.time()
    if tool == "allpairspy":
        from allpairspy import AllPairs
        rows = [list(p) for p in AllPairs([list(range(v)) for v in levels])]
    else:
        rows = aetg(t, levels, cands=20 if t > 2 else 50)
    secs = time.time() - t0
    ok = missing(rows, t, levels) == 0
    return "%s\t%s\t%d\t%s\t%.2f" % (iid, tool, len(rows), "true" if ok else "false", secs)


def main():
    insts = read_instances(sys.argv[1])
    timeout = float(sys.argv[2]) if len(sys.argv) > 2 else 600.0
    jobs = []
    for inst in insts:
        if inst[3]:
            continue  # neither baseline handles constraints
        if inst[1] == 2:
            jobs.append(("allpairspy", inst))
        jobs.append(("AETG", inst))
    print("id\ttool\trows\tvalid\tseconds", flush=True)
    with mp.Pool(3) as pool:
        res = [(j, pool.apply_async(run_one, (j,))) for j in jobs]
        for j, r in res:
            try:
                print(r.get(timeout=timeout), flush=True)
            except mp.TimeoutError:
                print("%s\t%s\t-\ttimeout\t>%d" % (j[1][0], j[0], timeout), flush=True)


if __name__ == "__main__":
    main()
