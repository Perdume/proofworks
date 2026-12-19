#!/usr/bin/env python3
"""Summarize which prefixes a `msearch3 ... -v -v` run finished (stderr lines "prefix i/P done (Ts)", i 1-based).
usage: done_ranges.py LOG [LOG ...] [FROM TO]   prints refuted prefix ranges [a, b) and the ranges still open in
[FROM, TO), over all the logs together.
A prefix is listed only after its whole subtree was searched without a solution (msearch3 stops and prints FOUND
at the first solution), so a killed run still certifies the listed prefixes."""
import re, sys

args = sys.argv[1:]
bounds = []
while len(args) > 1 and len(bounds) < 2 and args[-1].isdigit():
    bounds.insert(0, int(args.pop()))
if len(bounds) == 1:  # a lone trailing number is not a range
    args.append(str(bounds.pop()))
done, total = set(), None
for log in args:
    for ln in open(log, errors="replace"):
        m = re.match(r"prefix (\d+)/(\d+) done", ln)
        if m:
            if total is not None and int(m.group(2)) != total:
                sys.exit(f"{log}: prefix count {m.group(2)} differs from {total}")
            done.add(int(m.group(1)) - 1); total = int(m.group(2))
lo, hi = bounds if bounds else (0, total or 0)

def ranges(xs):
    out, xs = [], sorted(xs)
    for x in xs:
        if out and out[-1][1] == x: out[-1][1] = x + 1
        else: out.append([x, x + 1])
    return out

d = [x for x in done if lo <= x < hi]
rest = [x for x in range(lo, hi) if x not in done]
print(f"refuted {len(d)} of {hi - lo} prefixes in [{lo}, {hi}):", " ".join(f"[{a},{b})" for a, b in ranges(d)))
print(f"open {len(rest)}:", " ".join(f"[{a},{b})" for a, b in ranges(rest)))
