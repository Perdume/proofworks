#!/usr/bin/env python3
"""Soundness on requests never recorded: generate N random (r set) and 3N/10
well-formed (c set) requests from seed S on, run the eleven parsers, and check
per target that every request multiguard accepts under Policy::targets({t}) is
read by t exactly as multiguard reads it.

  fresh.py [--n N] [--seed S]      (exit 1 on any violation)
"""
import argparse
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(HERE, "oracles"))
from run import ORACLES, run_all  # noqa: E402

EXE = os.path.join(ROOT, "target/release/examples/corpus")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=20000)
    ap.add_argument("--seed", type=int, default=1_000_000)
    a = ap.parse_args()
    subprocess.run(["cargo", "build", "-q", "--release", "-p", "multiguard", "--example", "corpus"], cwd=ROOT, check=True)
    with tempfile.TemporaryDirectory() as td:
        cases, raw, diag, rules = (os.path.join(td, f) for f in ("cases.tsv", "raw.tsv", "diag.tsv", "rules.tsv"))
        subprocess.run([EXE, "export", cases, str(a.n), str(a.seed)], check=True)
        # run.py wants `id \t ct \t body`; export writes `id \t case id \t ct \t body`.
        lines = []
        for ln in open(cases):
            tag, _, cth, bh = ln.rstrip("\n").split("\t")
            lines.append(f"{tag}\t{cth}\t{bh}\n")
        t0 = time.time()
        views = run_all(lines)
        print(f"requests {len(lines)} (seeds {a.seed}..{a.seed + a.n}) x {len(views)} parsers in {time.time() - t0:.0f}s")
        with open(raw, "w") as f:
            for ln in lines:
                cid = ln.split("\t", 1)[0]
                for o in ORACLES:
                    f.write(f"{cid}\t{o}\t{views[o][cid]}\n")
        with open(cases + ".3", "w") as f:
            f.writelines(lines)
        subprocess.run([EXE, "diag", cases + ".3", diag], check=True)
        with open(rules, "w") as f:
            subprocess.run([EXE, "rules"], stdout=f, check=True)
        r = subprocess.run([sys.executable, os.path.join(HERE, "analyze.py"), diag, raw, "--rules", rules], capture_output=True, text=True)
        sys.stdout.write(r.stdout)
        if r.returncode:
            sys.exit("SOUNDNESS: violations on fresh requests")
        print("SOUNDNESS: 0 violations on fresh requests")


if __name__ == "__main__":
    main()
