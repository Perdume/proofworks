#!/usr/bin/env python3
"""Run solve.py on a list of prefixes in parallel, one work directory per job.

    python3 research/sortnet/batch.py JOBS.tsv --jobs 2 --log results/runs2.jsonl [--found DIR]

Each non-comment line of JOBS.tsv is
`prefix<TAB>suffix depth[<TAB>encode flags[<TAB>timeout s[<TAB>CaDiCaL options]]]`, for example
`results/prefixes/x.txt<TAB>8<TAB>--merge-last<TAB>7200<TAB>stabilizeonly=1,seed=3`. Runtimes are
heavy-tailed (RESULTS.md 8.9), so a list of seeds with a moderate timeout is a restart portfolio. Every run appends one JSON
line to --log (see solve.py). A SAT answer is decoded and checked over all inputs by
`sortnet search decode` before the network is written to --found.
"""
import argparse, hashlib, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor, as_completed

HERE = os.path.dirname(os.path.abspath(__file__))


def run(line, a):
    f = line.split("\t")
    prefix, depth = f[0], f[1]
    flags = f[2] if len(f) > 2 else ""
    timeout = f[3] if len(f) > 3 and f[3] else "1800"
    config = f[4] if len(f) > 4 else ""
    h = hashlib.sha1((prefix + depth + flags + ("\t" + config if config else "")).encode()).hexdigest()[:8]
    out = os.path.join(a.found, h + "_" + os.path.basename(prefix))
    cmd = [sys.executable, os.path.join(HERE, "solve.py"), prefix, depth, "--timeout", timeout,
           "--log", a.log, "--out", out, "--work", os.path.join(a.work, h)]
    if flags:
        cmd.append("--enc-flags=" + flags)
    if config:
        cmd += ["--config", config]
    p = subprocess.run(cmd, capture_output=True, text=True)
    lines = p.stdout.strip().splitlines()
    return prefix, (flags + " " + config).strip(), lines[-1] if lines else "ERROR " + p.stderr[-300:]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("jobs_file")
    ap.add_argument("--jobs", type=int, default=2)
    ap.add_argument("--log", required=True)
    ap.add_argument("--found", default=os.path.join(HERE, "found"))
    ap.add_argument("--work", default="/tmp/sortnet-batch")
    a = ap.parse_args()
    os.makedirs(a.found, exist_ok=True)
    lines = [l.rstrip("\n") for l in open(a.jobs_file) if l.strip() and not l.startswith("#")]
    with ThreadPoolExecutor(a.jobs) as ex:
        for fut in as_completed([ex.submit(run, l, a) for l in lines]):
            prefix, flags, status = fut.result()
            print(f"{prefix} [{flags}]: {status}", flush=True)


if __name__ == "__main__":
    main()
