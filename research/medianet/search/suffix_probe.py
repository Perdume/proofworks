#!/usr/bin/env python3
"""suffix_probe: exact synthesis on the last L ops of a median program (OP-08).

The last L ops in SSA order are a convex window with one output (the median), so the
question "can those L ops be done with fewer?" needs no don't-care analysis beyond the cut:
the window inputs take only the patterns that occur on the care set, and the output must be
the majority bit on each. Uses synth2.synth_exact (no dead gates, distinct values) for every
g in G (default L-2 .. L) with a conflict budget, and prints SAT / UNSAT / budget per g.

usage: suffix_probe.py PROGRAM.mm L1,L2,.. [BUDGET] [G1,G2,..]
       DUMP=DIR suffix_probe.py ...   writes DIR/suffix_L<L>_g<g>.cnf instead of solving (for kissat)
"""
import os, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from resynth3 import Care  # noqa: E402
from resynth import SSA, parse, window_io  # noqa: E402
from synth2 import synth_exact  # noqa: E402


def main():
    p = parse(open(sys.argv[1]).read())
    Ls = [int(x) for x in sys.argv[2].split(",")]
    budget = int(sys.argv[3]) if len(sys.argv) > 3 else 3000000
    s = SSA.from_prog(p)
    care = Care(p.n, p.pre, 2)
    assert care.eval(s)
    users = s.users()
    N = len(s.ops)
    for L in Ls:
        win = list(range(s.n + N - L, s.n + N))
        ins, outs = window_io(s, users, win)
        pats, allowed = care.analyze(ins, outs)
        gs = [int(x) for x in sys.argv[4].split(",")] if len(sys.argv) > 4 else range(1, L + 1)
        for g in gs:
            if os.environ.get("DUMP"):
                path = os.path.join(os.environ["DUMP"], f"suffix_L{L}_g{g}.cnf")
                synth_exact(pats, allowed, len(outs), len(ins), g, dump=path)
                print(f"L={L} inputs={len(ins)} patterns={len(pats)} g={g}: wrote {path}")
                continue
            t = time.time()
            res = synth_exact(pats, allowed, len(outs), len(ins), g, budget)
            verdict = "SAT" if isinstance(res, tuple) else ("UNSAT" if res is None else "budget")
            print(f"L={L} inputs={len(ins)} patterns={len(pats)} g={g}: {verdict} ({time.time() - t:.1f}s)",
                  flush=True)
            if verdict == "SAT":
                break


if __name__ == "__main__":
    main()
