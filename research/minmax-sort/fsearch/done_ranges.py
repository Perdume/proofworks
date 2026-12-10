#!/usr/bin/env python3
"""Summarize which prefixes a `msearch3 ... -v -v` run finished (stderr lines "prefix i/P done (Ts)", i 1-based).
usage: done_ranges.py LOG [FROM TO]   prints refuted prefix ranges [a, b) and the ranges still open in [FROM, TO).
A prefix is listed only after its whole subtree was searched without a solution (msearch3 stops and prints FOUND
at the first solution), so a killed run still certifies the listed prefixes."""
import re, sys

log = sys.argv[1]
done, total = set(), None
for ln in open(log, errors="replace"):
    m = re.match(r"prefix (\d+)/(\d+) done", ln)
    if m:
        done.add(int(m.group(1)) - 1); total = int(m.group(2))
lo = int(sys.argv[2]) if len(sys.argv) > 2 else 0
hi = int(sys.argv[3]) if len(sys.argv) > 3 else (total or 0)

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
