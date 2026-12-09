#!/usr/bin/env python3
"""Exact B2 size of every symmetric function of n inputs, with LRAT-checked
lower bounds.

Classes are taken up to output complement and input complement (profile
reversal); both are free in B2. Two phases per class:

  find     s = 1, 2, ... without proofs until a cube is satisfiable; the
           circuit is evaluated on every row. This gives C = size(f) as an
           upper bound and a guess for the lower bound.
  certify  every s' in 1..C-1 again, every cube with an LRAT proof checked by
           lrat-check. Only then is C recorded as exact.

usage: table.py N [--depth M] [--jobs J] [--out results/symN.jsonl] [--only P,P]
                  [--phase find|certify|both]
"""
import argparse
import gzip
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run import decide  # noqa: E402


def classes(n):
    seen, out = set(), []
    for v in range(1 << (n + 1)):
        p = [(v >> i) & 1 for i in range(n + 1)]
        cands = [tuple(x ^ c for x in q) for q in (p, p[::-1]) for c in (0, 1)]
        rep = min(cands)
        if rep in seen:
            continue
        seen.add(rep)
        if len(set(rep)) == 1:
            continue  # constant
        out.append("".join(map(str, rep)))
    return out


def canon(prof):
    p = [int(ch) for ch in prof]
    return "".join(map(str, min(tuple(x ^ c for x in q) for q in (p, p[::-1]) for c in (0, 1))))


def read_jsonl(path):
    """Records of a .jsonl file, or of its .gz snapshot when only that exists
    (the big n = 5 cube log is committed gzipped)."""
    if os.path.exists(path):
        fh = open(path)
    elif os.path.exists(path + ".gz"):
        fh = gzip.open(path + ".gz", "rt")
    else:
        return []
    with fh:
        return [json.loads(line) for line in fh]


def certified_sizes(n):
    """Exact sizes of symmetric n-input classes whose every smaller size was
    refuted with checked LRAT proofs (results/sym{n}.jsonl)."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "results", f"sym{n}.jsonl")
    if not os.path.exists(path):
        return {}
    unsat, sat = {}, {}
    for line in open(path):
        r = json.loads(line)
        if r["verdict"] == "UNSAT" and r["proof"]:
            unsat.setdefault(r["profile"], set()).add(r["s"])
        if r["verdict"] == "SAT":
            sat[r["profile"]] = min(sat.get(r["profile"], 99), r["s"])
    return {p: C for p, C in sat.items() if set(range(1, C)) <= unsat.get(p, set())}


def restriction_sizes(prof, sizes):
    """(C0, C1) for f|x=0 and f|x=1, from certified (n-1)-input sizes.
    Constant restrictions cost 0. Missing data -> None."""
    out = []
    for q in (prof[:-1], prof[1:]):
        if len(set(q)) == 1:
            out.append(0)
        elif len(q) == 2:   # one input left: a literal, size 0
            out.append(0)
        else:
            c = sizes.get(canon(q))
            if c is None:
                return None
            out.append(c)
    return tuple(out)


def load(out):
    done = {}
    if os.path.exists(out):
        for line in open(out):
            r = json.loads(line)
            done[(r["profile"], r["s"], r["proof"])] = r
    return done


def record(out, r):
    r["finished"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    with open(out, "a") as fh:
        fh.write(json.dumps(r) + "\n")


def find(n, prof, a, out, done, cubelog):
    s = 1
    while True:
        r = done.get((prof, s, False)) or done.get((prof, s, True))
        if r is None or r["verdict"] == "UNKNOWN":
            r = decide(n, prof, s, depth=min(a.depth, s), jobs=a.jobs, log=cubelog,
                       stop_on_sat=True, echo=False, proof=False, rsizes=a.rs.get(prof),
                       refine=a.refine, refine1=a.refine1)
            record(out, r)
        print("find", prof, s, r["verdict"], r["wall"], flush=True)
        if r["verdict"] == "SAT":
            return s
        if r["verdict"] != "UNSAT":
            return None
        s += 1


def certify(n, prof, C, a, out, done, cubelog):
    for s in range(1, C):
        r = done.get((prof, s, True))
        if r is None or r["verdict"] != "UNSAT":
            r = decide(n, prof, s, depth=min(a.depth, s), jobs=a.jobs, check=True,
                       log=cubelog, echo=False, proof=True, rsizes=a.rs.get(prof),
                       refine=a.refine, refine1=a.refine1)
            record(out, r)
        print("certify", prof, s, r["verdict"], r["wall"], flush=True)
        if r["verdict"] != "UNSAT":
            return False
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("--depth", type=int, default=4)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--out")
    ap.add_argument("--only")
    ap.add_argument("--phase", default="both")
    ap.add_argument("--refine", type=int, default=0)
    ap.add_argument("--refine1", type=int, help="refine depth for one-gate blocks (hardest cubes)")
    ap.add_argument("--ge", action="store_true",
                    help="gate-elimination budgets from the certified (n-1)-input table")
    a = ap.parse_args()
    out = a.out or f"results/sym{a.n}.jsonl"
    os.makedirs(os.path.dirname(out) or ".", exist_ok=True)
    cubelog = out.replace(".jsonl", ".cubes.jsonl")
    todo = a.only.split(",") if a.only else classes(a.n)
    a.rs = {}
    if a.ge:
        prev = certified_sizes(a.n - 1)
        for prof in todo:
            a.rs[prof] = restriction_sizes(prof, prev)
            print("rsizes", prof, a.rs[prof], flush=True)
    sizes = {}
    if a.phase in ("find", "both"):
        for prof in todo:
            sizes[prof] = find(a.n, prof, a, out, load(out), cubelog)
    if a.phase in ("certify", "both"):
        for prof in todo:
            C = sizes.get(prof)
            if C is None:
                C = min((r["s"] for r in load(out).values()
                         if r["profile"] == prof and r["verdict"] == "SAT"), default=None)
            if C is None:
                print("certify", prof, "no upper bound yet", flush=True)
                continue
            ok = certify(a.n, prof, C, a, out, load(out), cubelog)
            print("EXACT" if ok else "OPEN", prof, C, flush=True)


if __name__ == "__main__":
    main()
