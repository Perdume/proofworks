#!/usr/bin/env python3
"""The record loop: scanned prefixes -> greedy 6th layer -> SAT for the rest -> verify -> log.

    python3 research/sortnet/loop.py --scan scan30.tsv --n 30 --depth 13 --distinct 6 --ranks 2 \
        --jobs 2 --timeout 1800 --log research/sortnet/results/runs.jsonl --found research/sortnet/found

Reads a TSV from scan.py (out6, out5, outer, inner), takes the best `--distinct` rows with
distinct out6 values, builds each nested 5-layer prefix plus its `--ranks` best greedy 6th layers,
and runs solve.py on every resulting 6-layer prefix with suffix depth `depth - 6`. A SAT answer is
decoded and checked over all 2^n inputs by `sortnet search decode` before it is written to
`--found`. Every run (SAT, UNSAT, TIMEOUT) is appended to `--log`; the UNSAT rows are the
"no depth-d completion under this prefix" table. Stops early once a verified network is found
unless --keep-going.
"""
import argparse, glob, json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor, as_completed

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def build(n, outer, inner, ranks, work):
    spec = f"nest:file:{outer}+file:{inner}"
    tag = f"n{n}_" + os.path.basename(outer)[:-4] + "__" + os.path.basename(inner)[:-4]
    d = os.path.join(work, tag)
    os.makedirs(d, exist_ok=True)
    subprocess.run([BIN, "search", "prefix", spec, "--beam", "64", "--keep", str(ranks), "--threads", "1", "--out", d],
                   check=True, capture_output=True)
    return sorted(glob.glob(os.path.join(d, "p*.txt")))[:ranks]


def solve(prefix, suffix_depth, timeout, log, found, extra):
    out = os.path.join(found, os.path.basename(os.path.dirname(prefix)) + "_" + os.path.basename(prefix))
    cmd = [sys.executable, os.path.join(HERE, "solve.py"), prefix, str(suffix_depth), "--timeout", str(timeout),
           "--log", log, "--out", out, "--work", "/tmp/sortnet-work"]
    if extra:
        cmd += ["--enc-flags=" + extra]
    p = subprocess.run(cmd, capture_output=True, text=True)
    status = p.stdout.strip().splitlines()[-1] if p.stdout.strip() else "ERROR " + p.stderr[-200:]
    ok = os.path.exists(out) and status.startswith("SAT")
    return prefix, status, out if ok else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scan", required=True)
    ap.add_argument("--n", type=int, required=True)
    ap.add_argument("--depth", type=int, default=13)
    ap.add_argument("--distinct", type=int, default=6)
    ap.add_argument("--ranks", type=int, default=2)
    ap.add_argument("--jobs", type=int, default=2)
    ap.add_argument("--timeout", type=float, default=1800)
    ap.add_argument("--log", default=os.path.join(HERE, "results", "runs.jsonl"))
    ap.add_argument("--found", default=os.path.join(HERE, "found"))
    ap.add_argument("--work", default="/tmp/sortnet-loop")
    ap.add_argument("--enc-flags", default="")
    ap.add_argument("--keep-going", action="store_true")
    a = ap.parse_args()
    os.makedirs(os.path.dirname(a.log), exist_ok=True)
    os.makedirs(a.found, exist_ok=True)
    rows, seen = [], set()
    for line in open(a.scan).read().splitlines()[1:]:
        out6, out5, outer, inner = line.split("\t")
        if out6 in seen:
            continue
        seen.add(out6)
        rows.append((int(out6), outer, inner))
        if len(rows) >= a.distinct:
            break
    prefixes = []
    for out6, outer, inner in rows:
        for p in build(a.n, outer, inner, a.ranks, a.work):
            prefixes.append(p)
    print(f"{len(prefixes)} prefixes for n={a.n} depth {a.depth}", flush=True)
    hit = None
    with ThreadPoolExecutor(a.jobs) as ex:
        futs = [ex.submit(solve, p, a.depth - 6, a.timeout, a.log, a.found, a.enc_flags) for p in prefixes]
        for f in as_completed(futs):
            prefix, status, net = f.result()
            print(f"{os.path.basename(os.path.dirname(prefix))}/{os.path.basename(prefix)}: {status}", flush=True)
            if net and not hit:
                hit = net
                print(f"FOUND verified network: {net}", flush=True)
                if not a.keep_going:
                    for g in futs:
                        g.cancel()
    print("done", "found=" + str(hit), flush=True)


if __name__ == "__main__":
    main()
