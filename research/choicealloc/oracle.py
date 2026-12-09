#!/usr/bin/env python3
"""Independent oracles for the choicealloc engine (R10-03), reusing the probe code.

    python3 -I oracle.py hungarian --cases 200 --seed 1 --out hungarian-200.jsonl
    python3 -I oracle.py maxsat <satkit> --cases 40 --seed 2 --out maxsat-40.jsonl
    python3 -I oracle.py p35 <satkit> --out p35.jsonl

`hungarian`: small choice problems (capacity 80-130% of the people, 1 to 5 choices each,
fixed places and forbidden choices mixed in), solved by the Kuhn-Munkres function of
research/nondev/probes10/p31_alloc.py (`hungarian`) with its cost table generalized from
3 to k choices. A choice that is forbidden is replaced by a place that has no seats, so the
other choices keep their rank; a person with a fixed place is taken out and the place's
capacity lowered by one. The optimum is decoded from the stacked cost into the policy
counts the Rust gate compares.

`maxsat`: problems the probe's MaxSAT encoding takes (exactly 3 choices, capacity at least
100%), encoded by `p31_alloc.wcnf` and solved by `satkit maxsat --time 60`. Only answers
proved optimal within the time are recorded as such.

`p35`: the reviewer-assignment probe (research/nondev/probes11/p35_panel.py): its 8 small
cases solved by MaxSAT (`p35_panel.wcnf` + satkit) and its 3 large cases with the probe's
own flow result and counts.

Every line is one JSON object; the Rust tests (crates/choicealloc/tests/oracle.rs) read
them. Output is deterministic for a given seed.
"""

import importlib.util
import json
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def load_probe(rel, ksat, work):
    """Import a probe script; they read argv[1] (satkit) and argv[2] (work dir) on import."""
    saved = sys.argv
    sys.argv = [rel, ksat, work]
    try:
        spec = importlib.util.spec_from_file_location(os.path.basename(rel)[:-3], os.path.join(ROOT, rel))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
    finally:
        sys.argv = saved
    return mod


def gen_costs(policy, k):
    """p31's cost table for k choices: rank r costs the sum of the digits it misses."""
    def costs(n):
        B = n + 1
        if policy == "rank-maximal":  # 1st → 1st+2nd → ... → assigned
            W = [B ** (k - t) for t in range(1, k + 1)]
            return [sum(W[:r]) for r in range(k)], sum(W)
        W0 = B ** (k - 1)  # unassigned, then 1st, then 1st+2nd, ...
        W = [B ** (k - 1 - t) for t in range(1, k)]
        return [sum(W[:r]) for r in range(k)], W0 + sum(W)
    return costs


def decode(cost, n, k, policy):
    """Digits of a stacked cost in base n + 1, most important first."""
    B, digits = n + 1, []
    for t in range(k - 1, -1, -1):
        digits.append(cost // B ** t)
        cost %= B ** t
    return digits


def small_case(R):
    n = R.randint(5, 40)
    m = R.randint(2, 8)
    seats = round(n * R.uniform(0.8, 1.3))
    cap = [0] * m
    for _ in range(seats):
        cap[R.randrange(m)] += 1
    prefs = [R.sample(range(m), R.randint(1, min(5, m))) for _ in range(n)]
    fixed, forbid, left = [], [], cap[:]
    for i in range(n):
        if R.random() < 0.1:
            open_ = [j for j in range(m) if left[j] > 0]
            if open_:
                j = R.choice(open_)
                left[j] -= 1
                fixed.append([i, j])
                continue
        for j in prefs[i]:
            if R.random() < 0.1:
                forbid.append([i, j])
    return cap, prefs, fixed, forbid


def cmd_hungarian(args):
    cases, seed, out = int(args.cases), int(args.seed), args.out
    with tempfile.TemporaryDirectory() as work:
        p31 = load_probe("research/nondev/probes10/p31_alloc.py", "-", work)
        # the reuse is faithful: for 3 choices the generalized table is the probe's own
        for pol, env in (("min-unassigned", "미배정 최소"), ("rank-maximal", "1지망 최대")):
            p31.POLICY = env
            for n in (3, 17, 40):
                assert gen_costs(pol, 3)(n) == p31.costs(n), (pol, n)
        R = random.Random(seed)
        lines = []
        for case in range(cases):
            cap, prefs, fixed, forbid = small_case(R)
            policy = "min-unassigned" if case % 2 == 0 else "rank-maximal"
            k = max(len(p) for p in prefs)
            fixed_people = {i for i, _ in fixed}
            ncap = cap[:]
            for _, j in fixed:
                ncap[j] -= 1
            # forbidden choices become a place with no seats (rank of the others kept)
            fb = {(i, j) for i, j in forbid}
            net_prefs = [[(j if (i, j) not in fb else -1 - r) for r, j in enumerate(p)]
                         for i, p in enumerate(prefs) if i not in fixed_people]
            n2 = len(net_prefs)
            p31.costs = gen_costs(policy, k)
            opt = p31.hungarian(net_prefs, ncap) if n2 else 0
            value = decode(opt, n2, k, policy)
            lines.append({"case": case, "policy": policy, "cap": cap, "prefs": prefs, "fixed": fixed,
                          "forbid": forbid, "cost": opt, "value": value})
    write(out, lines)
    print(f"hungarian: {cases} cases -> {out}")


def cmd_maxsat(args):
    cases, seed, out = int(args.cases), int(args.seed), args.out
    with tempfile.TemporaryDirectory() as work:
        p31 = load_probe("research/nondev/probes10/p31_alloc.py", args.ksat, work)
        R = random.Random(seed)
        lines, proved = [], 0
        for case in range(cases):
            n, m = R.randint(6, 14), R.randint(3, 5)
            tight = R.choice([1.0, 1.1, 1.2, 1.3])
            cap = [0] * m
            for t in range(round(n * tight)):
                cap[t % m] += 1
            R.shuffle(cap)
            prefs = [R.sample(range(m), 3) for _ in range(n)]
            policy = "min-unassigned" if case % 2 == 0 else "rank-maximal"
            p31.costs = gen_costs(policy, 3)
            path = os.path.join(work, f"m{case}.wcnf")
            p31.wcnf(prefs, cap, path)
            res = subprocess.run([args.ksat, "maxsat", "--time", "60", path], capture_output=True, text=True).stdout
            o = [int(l.split()[1]) for l in res.splitlines() if l.startswith("o ")]
            ok = "s OPTIMUM FOUND" in res and bool(o)
            proved += ok
            rec = {"case": case, "policy": policy, "cap": cap, "prefs": prefs, "proved": ok}
            if ok:
                rec["cost"] = o[-1]
                rec["value"] = decode(o[-1], n, 3, policy)
            lines.append(rec)
    write(out, lines)
    print(f"maxsat: {proved}/{cases} proved optimal within 60 s -> {out}")


def rows_of(score, conflict):
    """Score table as one string per person: a digit per place, 'x' when excluded."""
    return ["".join("x" if (i, j) in conflict else str(s) for j, s in enumerate(row)) for i, row in enumerate(score)]


def cmd_p35(args):
    with tempfile.TemporaryDirectory() as work:
        p35 = load_probe("research/nondev/probes11/p35_panel.py", args.ksat, work)
        lines = []
        for seed in range(8):
            score, conflict, cap = p35.inst(16, 6, 2, seed)
            asg, full = p35.mcf(score, conflict, cap, 2)
            flow_opt = p35.objective(score, asg, 2)
            path = os.path.join(work, f"p{seed}.wcnf")
            p35.wcnf(score, conflict, cap, 2, path)
            res = subprocess.run([args.ksat, "maxsat", "--time", "60", path], capture_output=True, text=True).stdout
            o = [int(l.split()[1]) for l in res.splitlines() if l.startswith("o ")]
            ok = "s OPTIMUM FOUND" in res and bool(o)
            lines.append({"kind": "small", "seed": seed, "per": 2, "cap": cap, "rows": rows_of(score, conflict),
                          "full": full, "flow": flow_opt, "proved": ok, "maxsat": o[-1] if ok else None})
        for I, J, r in ((120, 24, 3), (400, 40, 3), (1000, 60, 2)):
            score, conflict, cap = p35.inst(I, J, r, 7)
            asg, full = p35.mcf(score, conflict, cap, r)
            miss, zero, tot, three = p35.report(score, asg, r)
            lines.append({"kind": "large", "seed": 7, "per": r, "cap": cap, "rows": rows_of(score, conflict),
                          "full": full, "flow": p35.objective(score, asg, r),
                          "report": {"unfilled": miss, "zero": zero, "total": tot, "top": three}})
    write(args.out, lines)
    print(f"p35: 8 small + 3 large cases -> {args.out}")


def write(path, lines):
    with open(path, "w", encoding="utf-8") as f:
        for x in lines:
            f.write(json.dumps(x, ensure_ascii=False, separators=(",", ":")) + "\n")


class Args:
    pass


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__)
        return 0 if len(argv) >= 2 else 2
    a = Args()
    cmd, rest = argv[1], argv[2:]
    pos = []
    a.cases, a.seed, a.out = "200", "1", "/dev/stdout"
    while rest:
        x = rest.pop(0)
        if x in ("--cases", "--seed", "--out"):
            setattr(a, x[2:], rest.pop(0))
        else:
            pos.append(x)
    if cmd in ("maxsat", "p35"):
        if not pos:
            print(f"oracle.py {cmd}: give the satkit binary", file=sys.stderr)
            return 2
        a.ksat = os.path.abspath(pos[0])
    {"hungarian": cmd_hungarian, "maxsat": cmd_maxsat, "p35": cmd_p35}[cmd](a)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
