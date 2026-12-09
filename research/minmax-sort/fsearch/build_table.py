#!/usr/bin/env python3
"""Build the table of exact multi-output costs M_m(J) bottom-up with msearch.

M_m(J) = fewest fan-in-2 AND/OR gates computing THR_k^m for every k in J (= fewest min/max ops
returning those order statistics of m values). Each entry is decided by msearch runs that read
only entries for strictly smaller problems (m' < m, or m' == m and J' a proper subset of J): the
run at N = value-1 prints NONE (lower bound) and the run at N = value prints a circuit (upper
bound). Duals (k -> m+1-k) are recorded from the same run (LEMMAS.md L2 in research/medianet).

usage: build_table.py MSEARCH TABLE_OUT [--max-m 5] [--only m:ranks] [--limit-s SECONDS] [-j T]
"""
import argparse, itertools, subprocess, sys, time

ap = argparse.ArgumentParser()
ap.add_argument("msearch"); ap.add_argument("table")
ap.add_argument("--max-m", type=int, default=5)
ap.add_argument("--min-m", type=int, default=2)
ap.add_argument("--only", action="append", default=[])
ap.add_argument("--limit-s", type=float, default=3600)
ap.add_argument("-j", type=int, default=4)
ap.add_argument("-F", type=int, default=1)
ap.add_argument("-D", type=int, default=3)
ap.add_argument("--start", action="append", default=[], help="m:ranks:N first N to try (lower N must be refuted already)")
ap.add_argument("--logs", default=None)
a = ap.parse_args()

def mask(js): return sum(1 << (k - 1) for k in js)
def dual(m, js): return sorted(m + 1 - k for k in js)

table = {}
try:
    for line in open(a.table):
        if line.strip() and not line.startswith("#"):
            m, mk, v = line.split()[:3]; table[(int(m), int(mk))] = int(v)
except FileNotFoundError:
    open(a.table, "w").write("# m mask value   (mask bit k-1 = THR_k^m); written by build_table.py\n")

def record(m, js, v, note):
    with open(a.table, "a") as f:
        for J in {tuple(js), tuple(dual(m, js))}:
            if (m, mask(J)) not in table:
                table[(m, mask(J))] = v
                f.write(f"{m} {mask(J)} {v}   # ranks {','.join(map(str, J))}: {note}\n")

jobs = []
for m in range(a.min_m, a.max_m + 1):
    for size in range(1, m + 1):
        for js in itertools.combinations(range(1, m + 1), size):
            if a.only and f"{m}:{','.join(map(str, js))}" not in a.only:
                continue
            jobs.append((m, list(js)))
for m, js in jobs:
    if (m, mask(js)) in table:
        continue
    lo = max([table.get((m, mask(sub)), 0) for r in range(1, len(js)) for sub in itertools.combinations(js, r)] + [len(js)])
    N = lo
    for s in a.start:
        mm, rr, nn = s.split(":")
        if int(mm) == m and rr == ",".join(map(str, js)): N = int(nn)
    t_all = time.time()
    while True:
        t0 = time.time()
        p = subprocess.run([a.msearch, str(m), str(N), "-k", ",".join(map(str, js)), "-t", a.table,
                            "-j", str(a.j), "-F", str(a.F), "-D", str(min(a.D, N))],
                           capture_output=True, text=True, timeout=a.limit_s)
        dt = time.time() - t0
        if a.logs:
            open(f"{a.logs}/m{m}_{','.join(map(str, js))}_N{N}.out", "w").write(p.stdout)
            open(f"{a.logs}/m{m}_{','.join(map(str, js))}_N{N}.err", "w").write(p.stderr)
        stat = p.stderr.strip().splitlines()[-1] if p.stderr.strip() else ""
        print(f"m={m} ranks={js} N={N}: rc={p.returncode} {dt:.1f}s | {stat}", flush=True)
        if p.returncode == 10:
            record(m, js, N, f"NONE <= {N-1}, FOUND {N}" + (f" (runs from N={lo})" if lo != N else ""))
            break
        if p.returncode != 20:
            print(p.stdout, p.stderr); sys.exit(1)
        N += 1
