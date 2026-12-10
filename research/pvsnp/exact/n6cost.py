"""What would n = 6 cost? Time a stratified random sample of cubes at one size.

    python3 n6cost.py 0010010 12 --sample 6 --timeout 450
    python3 n6cost.py 0010010 13 --find          # upper bound: stop at first SAT

Strata are the cube kinds (closed_at = size of the input-gate block, None if
the block is still open): the one-gate blocks hold the hard cubes at n = 5.
`--sample k` draws k cubes per stratum (2k from the largest).

The gate-elimination budgets come from the certified n = 5 table
(results/sym5.jsonl), so run this only after those classes are EXACT.
Every record goes to results/n6cost.jsonl; the last line printed is the
extrapolation: cubes x mean seconds, with timed-out cubes counted at the
timeout (so the estimate is a lower bound on the real cost).
"""
import argparse
import json
import os
import random
import time

from cubes import cubes
from run import decide
from table import canon, certified_sizes, restriction_sizes

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("profile")
    ap.add_argument("s", type=int)
    ap.add_argument("--depth", type=int, default=4)
    ap.add_argument("--refine", type=int, default=2)
    ap.add_argument("--refine1", type=int, default=3)
    ap.add_argument("--sample", type=int, default=6)
    ap.add_argument("--timeout", type=int, default=600)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--proof", action="store_true", help="LRAT + lrat-check on the sample")
    ap.add_argument("--find", action="store_true", help="all cubes, stop at first SAT")
    ap.add_argument("--out", default=os.path.join(HERE, "results", "n6cost.jsonl"))
    a = ap.parse_args()

    n = len(a.profile) - 1
    prof = canon(a.profile)
    rs = restriction_sizes(prof, certified_sizes(n - 1))
    if rs is None or None in rs:
        raise SystemExit(f"restrictions of {prof} are not certified yet: {rs}")
    cs = cubes(n, a.s, a.depth, a.refine, a.refine1)
    total = len(cs)
    strata = {}
    for i, (_, m) in enumerate(cs):
        strata.setdefault(m, []).append(i)
    if a.find:
        only = None
    else:
        rnd = random.Random(a.seed)
        big = max(strata, key=lambda m: len(strata[m]))
        only = sorted(i for m, ids in strata.items()
                      for i in rnd.sample(ids, min(len(ids), a.sample * (2 if m == big else 1))))
    log = a.out.replace(".jsonl", ".cubes.jsonl")
    start = sum(1 for _ in open(log)) if os.path.exists(log) else 0
    t0 = time.time()
    r = decide(n, prof, a.s, depth=a.depth, jobs=a.jobs, timeout=a.timeout, log=log,
               only=only, stop_on_sat=a.find, echo=True, proof=a.proof, check=a.proof,
               rsizes=rs, refine=a.refine, refine1=a.refine1)
    wall = time.time() - t0

    # per-cube seconds of this run (the lines it appended to the cube log);
    # a timed-out cube counts as the full timeout
    with open(log) as fh:
        mine = [json.loads(line) for line in fh][start:]
    est = None
    if mine and not a.find:
        by = {}
        for c in mine:
            if c["result"] == "CANCELLED":
                continue
            t = c["secs"] if c["result"] in ("UNSAT", "SAT") else float(a.timeout)
            by.setdefault(c["closed_at"], []).append((t, c["result"]))
        rows = {}
        cpu = 0.0
        for m, xs in by.items():
            ts = sorted(t for t, _ in xs)
            mean = sum(ts) / len(ts)
            cpu += len(strata[m]) * mean
            rows[str(m)] = {"cubes": len(strata[m]), "sampled": len(ts),
                            "timed_out": sum(r == "UNKNOWN" for _, r in xs),
                            "mean": round(mean, 1), "median": round(ts[len(ts) // 2], 1),
                            "max": round(ts[-1], 1)}
        est = {"cubes_total": total, "strata": rows, "est_cpu_hours": round(cpu / 3600, 1),
               "est_wall_hours_4cores": round(cpu / 3600 / 4, 1),
               "lower_bound": any(v["timed_out"] for v in rows.values())}
    res = {"n": n, "profile": prof, "s": a.s, "rsizes": list(rs), "depth": a.depth,
           "refine": a.refine, "refine1": a.refine1, "proof": a.proof, "timeout": a.timeout, "seed": a.seed,
           "find": a.find, "verdict": r["verdict"], "wall": round(wall, 1), "estimate": est,
           "circuit": r.get("circuit"),
           "finished": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    with open(a.out, "a") as fh:
        fh.write(json.dumps(res) + "\n")
    print(json.dumps(res), flush=True)


if __name__ == "__main__":
    main()
