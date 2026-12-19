#!/usr/bin/env python3
"""Re-run single prefix orbits of a committed one-job-per-prefix log and compare with it.

usage: rerun_prefixes.py MSEARCH3 LOG P [P ...]
       rerun_prefixes.py MSEARCH3 LOG --sample K [--seed S]

LOG is a log with one block per prefix orbit ('## prefix P ...', e.g. logs/sort5_N17_2026-12-18.log).
For each chosen P this runs `MSEARCH3 5 17 -t TABLE.txt -j 1 -D 4 -v -v -P P:P+1` (TABLE.txt of this
directory) and requires the same stdout line and the same statistics line as the log, apart from
the time. With one thread msearch3 visits the same nodes in the same order on every machine, so a
match shows that the block is this program's output for that orbit (the node count alone has
millions of possible values). The run takes as long as the log says (see `time=`).
"""
import random, re, subprocess, sys, os

here = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]
if len(args) < 3:
    sys.exit(__doc__)
exe, log, rest = args[0], args[1], args[2:]
blocks, cur = {}, None
for ln in open(log):
    m = re.match(r"## prefix (\d+)\b", ln)
    if m:
        cur = int(m.group(1)); blocks[cur] = []
    elif cur is not None:
        blocks[cur].append(ln.rstrip("\n"))
if rest[0] == "--sample":
    k = int(rest[1]); seed = int(rest[3]) if len(rest) > 3 and rest[2] == "--seed" else 1
    chosen = sorted(random.Random(seed).sample(sorted(blocks), k))
else:
    chosen = [int(x) for x in rest]

def key(lines):
    stat = [l for l in lines if " nodes=" in l and "time=" in l]
    none = [l for l in lines if l.startswith("NONE <= ") or l.startswith("FOUND")]
    if len(stat) != 1 or len(none) != 1:
        return None
    return re.sub(r" time=[\d.]+s$", "", stat[0]), none[0]

fail = 0
for p in chosen:
    if p not in blocks or key(blocks[p]) is None:
        print(f"prefix {p}: no complete block in {log}"); fail = 1; continue
    want = key(blocks[p])
    r = subprocess.run([exe, "5", "17", "-t", os.path.join(here, "TABLE.txt"), "-j", "1", "-D", "4", "-v", "-v",
                        "-P", f"{p}:{p + 1}"], capture_output=True, text=True)
    got = key((r.stderr + r.stdout).splitlines())
    ok = got == want and r.returncode == 20
    print(f"prefix {p}: {'same output' if ok else 'DIFFERENT'} (exit {r.returncode})")
    if not ok:
        print("  log:", want, "\n  run:", got); fail = 1
sys.exit(fail)
