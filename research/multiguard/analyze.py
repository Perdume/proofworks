#!/usr/bin/env python3
"""Compare multiguard's reading with every oracle's, case by case.

  analyze.py DIAG.tsv RAW.tsv [--show RULE|unexplained] [--limit N]

DIAG.tsv: `cargo run -p multiguard --example corpus -- diag CASES DIAG`.
RAW.tsv:  `oracles/run.py CASES --raw RAW`.

Prints, for framing rules: how many rejected cases the parsers actually split
on; for semantic rules: which parsers read differently from multiguard when the
rule is the only one firing (the rule's `protects` set must cover them); and
every accepted case some parser reads differently with no rule firing.
"""
import argparse
import collections
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "oracles"))
from run import ORACLES, norm  # noqa: E402

ORDERED = {"go-reader", "starlette", "busboy", "undici", "multer"}


def load(diag, raw):
    views = collections.defaultdict(dict)
    for ln in open(raw):
        cid, o, v = ln.rstrip("\n").split("\t", 2)
        views[cid][o] = v
    cases = []
    for ln in open(diag):
        cid, hard, soft, lv, mv = ln.rstrip("\n").split("\t")
        cases.append((cid, hard, [s for s in soft.split(",") if s], lv, mv, views[cid]))
    return cases


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("diag")
    ap.add_argument("raw")
    ap.add_argument("--show")
    ap.add_argument("--limit", type=int, default=8)
    ap.add_argument("--rules", help="output of `corpus rules`: check per-target soundness")
    a = ap.parse_args()
    if a.rules:
        sys.exit(1 if check(a) else 0)
    cases = load(a.diag, a.raw)
    names = list(ORACLES)
    hard = collections.Counter()
    hard_split = collections.Counter()
    single = collections.defaultdict(collections.Counter)  # rule -> oracle -> n
    single_n = collections.Counter()
    multi_uncovered = []
    unexplained = []
    shown = 0
    accepted_all = 0
    for cid, h, soft, lv, mv, views in cases:
        nv = {o: norm(views[o]) for o in names if o in views}
        if h != "-":
            hard[h] += 1
            # split: parsers do not all agree (L and M views compared through their own kinds)
            ls = {v for o, v in nv.items() if o in ORDERED}
            ms = {v for o, v in nv.items() if o not in ORDERED}
            errs = {v == "E" for v in nv.values()}
            if len(ls) > 1 or len(ms) > 1 or len(errs) > 1:
                hard_split[h] += 1
            if a.show == h and shown < a.limit:
                shown += 1
                print(f"--- {cid} {h}")
                for o in names:
                    print(f"   {o:11} {views.get(o, '?')[:150]}")
            continue
        dis = [o for o in names if nv.get(o) != (lv if o in ORDERED else mv)]
        if not soft:
            if dis:
                unexplained.append((cid, dis))
                if a.show == "unexplained" and shown < a.limit:
                    shown += 1
                    print(f"--- {cid} unexplained: {','.join(dis)}")
                    print(f"   multiguard  {lv[:150]}")
                    for o in dis:
                        print(f"   {o:11} {views.get(o, '?')[:150]}")
            else:
                accepted_all += 1
            continue
        if len(soft) == 1:
            single_n[soft[0]] += 1
            for o in dis:
                single[soft[0]][o] += 1
            if a.show == soft[0] and dis and shown < a.limit:
                shown += 1
                print(f"--- {cid} {soft[0]}: {','.join(dis)}")
                print(f"   multiguard  {lv[:150]}")
                for o in dis:
                    print(f"   {o:11} {views.get(o, '?')[:150]}")
        else:
            multi_uncovered.append((cid, soft, dis))
    if a.show:
        return
    print(f"{len(cases)} cases; {sum(hard.values())} framing-rejected; {accepted_all} accepted with no rule and all parsers agreeing")
    print("\nframing rules: rejected / of which parsers split")
    for r in sorted(hard):
        print(f"  {r}  {hard[r]:6} {hard_split[r]:6}")
    print("\nsemantic rules alone: cases / parsers reading differently (count)")
    for r in sorted(set(single_n) | set(single)):
        print(f"  {r}  {single_n[r]:6}  " + " ".join(f"{o}:{n}" for o, n in single[r].most_common()))
    print(f"\nunexplained accepted cases: {len(unexplained)}")
    c = collections.Counter(o for _, d in unexplained for o in d)
    print("  by parser: " + " ".join(f"{o}:{n}" for o, n in c.most_common()))
    for cid, d in unexplained[:10]:
        print(f"  {cid} {','.join(d)}")
    print(f"\nmulti-rule cases: {len(multi_uncovered)}")


def check(a):
    """Per target o: accepted under Policy::targets({o}) => o reads like multiguard."""
    kind, prot = {}, {}
    for ln in open(a.rules):
        code, k, p = ln.rstrip("\n").split("\t")
        kind[code] = k
        prot[code] = set(p.split(",")) if p else set()
    cases = load(a.diag, a.raw)
    viol = collections.defaultdict(collections.Counter)  # oracle -> frozenset(softs) -> n
    ex = {}
    acc = collections.Counter()
    for cid, h, soft, lv, mv, views in cases:
        if h != "-":
            continue
        for o in ORACLES:
            if any(o in prot[r] for r in soft):
                continue
            acc[o] += 1
            if norm(views[o]) != (lv if o in ORDERED else mv):
                key = ",".join(soft) or "(none)"
                viol[o][key] += 1
                ex.setdefault((o, key), cid)
    total = sum(sum(c.values()) for c in viol.values())
    print(f"per-target soundness: {total} violations")
    for o in ORACLES:
        print(f"  {o:11} accepted {acc[o]:6}  violations {sum(viol[o].values())}")
        for key, n in viol[o].most_common(12):
            print(f"      {n:5}  [{key}]  e.g. {ex[(o, key)]}")
    return total


if __name__ == "__main__":
    main()
