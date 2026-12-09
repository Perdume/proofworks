#!/usr/bin/env python3
"""Stepwise termination prover for canonical-string SRSs, writing srscert certificates.

    python3 prove.py T-minus "f0>0f"          # Yolcu et al. Table 1 row
    python3 prove.py avoid 3 2                 # every nonconvergent trajectory hits 2 mod 8
    python3 prove.py avoid 4 2 10 --budget 600 # ... hits 2 or 10 mod 16
    python3 prove.py S-minus "tD>2D"

Each step finds a natural or arctic matrix interpretation (SAT, pysat CaDiCaL) under which
every remaining rule is weakly decreasing and at least one strictly; the strict rules are
removed. The proof ends when no rule remains. Every step is re-checked with exact integers
in Python before it is written, and again by the Rust checker (crates/srscert).
"""
import argparse
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import systems as S
from mi import find_step, NEG

def default_schedule(maxdim=8):
    """(kind, dim, bits) in rough order of encoding size; bits=1 means coefficients in {0,1}."""
    nat = [(d, b) for d in range(1, 9) for b in (1, 2, 3)]
    arc = [(d, b) for d in range(1, 7) for b in (2, 3)]
    sched = [("natural", d, b) for d, b in nat] + [("arctic", d, b) for d, b in arc]
    cost = lambda c: c[1] * c[1] * (c[2] + 1) * (1.6 if c[0] == "arctic" else 1.0)
    return [c for c in sorted(sched, key=cost) if c[1] <= maxdim]


def fmt(x):
    return "-" if x is NEG else str(x)


def step_lines(kind, d, direction, strict, interp, starts, ends):
    o_starts, o_ends = (starts, ends) if direction == "L" else (ends, starts)
    lines = ["step %s %d %s" % (kind, d, direction),
             "remove " + " ".join(S.rule_str(r) for r in strict)]
    for ch in sorted(interp):
        val = interp[ch]
        if ch in o_starts:
            lines.append("sym %s row %s" % (ch, " ".join(fmt(x) for x in val)))
        elif ch in o_ends:
            lines.append("sym %s vec %s" % (ch, " ".join(fmt(x) for x in val)))
        else:
            M, v = val
            lines.append("sym %s mat %s ; %s" % (
                ch, " / ".join(" ".join(fmt(x) for x in row) for row in M), " ".join(fmt(x) for x in v)))
    lines.append("endstep")
    return lines


def _worker(q, idx, rules, starts, ends, d, b, kind, direction, variant):
    try:
        solver, negative, shuffle = variant
        res, interp, strict, size = find_step(rules, starts, ends, d, b, kind, direction,
                                              solver=solver, negative=negative, shuffle=shuffle)
        q.put((idx, res, interp, strict, size))
    except Exception as e:  # report, never hang the portfolio
        q.put((idx, "error: %r" % (e,), None, None, None))


def portfolio_step(remaining, starts, ends, configs, timeout, jobs, deadline, unsat=None):
    """Run configs in parallel (jobs at a time); return the first SAT result or None.
    Configs that finish UNSAT are added to `unsat` (a set of indices) so later rounds skip them."""
    import multiprocessing as mp
    ctx = mp.get_context("fork")
    q = ctx.Queue()
    pending = [(i, c) for i, c in enumerate(configs) if unsat is None or i not in unsat]
    running = {}
    result = None
    while (pending or running) and result is None:
        while pending and len(running) < jobs:
            idx, (kind, d, b, direction, variant) = pending.pop(0)
            p = ctx.Process(target=_worker, args=(q, idx, remaining, starts, ends, d, b, kind, direction, variant))
            p.start()
            running[idx] = (p, time.time())
        try:
            idx, res, interp, strict, size = q.get(timeout=0.2)
            p, _ = running.pop(idx)
            p.join()
            if res is True:
                result = (configs[idx], interp, strict, size)
            elif res is False and unsat is not None:
                unsat.add(idx)
            elif isinstance(res, str):
                print("  worker", configs[idx], res)
        except Exception:
            pass
        now = time.time()
        for idx, (p, t) in list(running.items()):
            if now - t > timeout or (deadline and now > deadline):
                p.kill()
                p.join()
                running.pop(idx)
        if deadline and now > deadline:
            break
    for p, _ in running.values():
        p.kill()
        p.join()
    return result


VARIANTS = [("cadical195", True, None), ("cadical195", False, None), ("kissat404", False, 1)]


def prove(rules, starts, ends, schedule, timeout, budget, log=print, directions=("L", "R"), jobs=4,
          variants=VARIANTS):
    remaining = list(rules)
    steps = []
    t0 = time.time()
    deadline = t0 + budget if budget else None
    configs = [(k, d, b, dr, v) for k, d, b in schedule for dr in directions for v in variants]
    while remaining:
        t1 = time.time()
        # iterative deepening over the per-run time limit: quick SAT instances are found
        # first; runs that ended UNSAT are not repeated within this step
        unsat = set()
        r = None
        for tl in sorted({min(timeout, x) for x in (15, 90, 600, timeout)}):
            r = portfolio_step(remaining, starts, ends, configs, tl, jobs, deadline, unsat)
            if r is not None or (deadline and time.time() > deadline):
                break
        if r is None:
            return None, steps, remaining
        (kind, d, b, direction, variant), interp, strict, size = r
        log("  step %d: %s d=%d b=%d %s [%s%s] removes %s (%.1fs, %d vars, %d clauses)" % (
            len(steps) + 1, kind, d, b, direction, variant[0], "-neg" if variant[1] else "",
            " ".join(S.rule_str(x) for x in strict), time.time() - t1, size[0], size[1]))
        steps.append((kind, d, direction, strict, interp))
        remaining = [x for x in remaining if x not in strict]
    return True, steps, remaining


def certificate(name, claim, rules, starts, ends, steps):
    lines = ["srscert 1", "# " + name, "claim " + claim,
             "startsym " + "".join(sorted(starts)), "endsym " + "".join(sorted(ends))]
    for l, r in rules:
        lines.append("rule %s %s" % (l, r))
    for kind, d, direction, strict, interp in steps:
        lines += step_lines(kind, d, direction, strict, interp, starts, ends)
    lines.append("qed")
    return "\n".join(lines) + "\n"


def build(args):
    if args.what == "T-minus":
        d, x = S.system_T()
        rules = [r for r in d + x if S.rule_str(r) != args.params[0]]
        assert len(rules) == 10, args.params
        return rules, {"B"}, {"E"}, "T-minus " + args.params[0]
    if args.what == "S-minus":
        d, x = S.system_S()
        rules = [r for r in d + x if S.rule_str(r) != args.params[0]]
        assert len(rules) == 11, args.params
        return rules, {"B"}, {"D"}, "S-minus " + args.params[0]
    if args.what == "avoid":
        k = int(args.params[0])
        avoid = [int(p) for p in args.params[1:]]
        dyn, aux, kind = S.avoid_system(k, avoid, args.kind)
        return dyn + aux, {"B"}, {"E"}, "avoid %d %s %s" % (k, kind, ",".join(map(str, sorted(avoid))))
    raise SystemExit("unknown system " + args.what)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("what")
    ap.add_argument("params", nargs="*")
    ap.add_argument("--kind", default=None, help="avoid: C | Ceven | Todd")
    ap.add_argument("--timeout", type=float, default=30, help="per SAT call, seconds")
    ap.add_argument("--budget", type=float, default=0, help="whole proof, seconds (0 = none)")
    ap.add_argument("--maxdim", type=int, default=8)
    ap.add_argument("--only", default=None, help="natural | arctic")
    ap.add_argument("--dirs", default="LR")
    ap.add_argument("--out", default=None)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--log", default=None, help="append a JSON line with the outcome")
    args = ap.parse_args()
    rules, starts, ends, claim = build(args)
    sched = [s for s in default_schedule(args.maxdim) if args.only in (None, s[0])]
    print("claim:", claim, "|", len(rules), "rules")
    t0 = time.time()
    ok, steps, remaining = prove(rules, starts, ends, sched, args.timeout, args.budget,
                                 directions=tuple(args.dirs), jobs=args.jobs)
    dt = time.time() - t0
    if ok:
        print("PROVED in %.1fs, %d steps" % (dt, len(steps)))
        cert = certificate(claim, claim, rules, starts, ends, steps)
        if args.out:
            with open(args.out, "w") as f:
                f.write(cert)
            print("wrote", args.out)
    else:
        print("NOT PROVED after %.1fs; %d steps found; remaining: %s" % (
            dt, len(steps), " ".join(S.rule_str(r) for r in remaining)))
    if args.log:
        with open(args.log, "a") as f:
            f.write(json.dumps({"claim": claim, "proved": bool(ok), "seconds": round(dt, 1),
                                "steps": [(k, d, dr, [S.rule_str(r) for r in st]) for k, d, dr, st, _ in steps],
                                "remaining": [S.rule_str(r) for r in remaining],
                                "timeout": args.timeout, "budget": args.budget,
                                "maxdim": args.maxdim}) + "\n")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
