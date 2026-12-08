#!/usr/bin/env python3
"""Rank nested 5-layer prefixes by the size of their outputs after a greedy 6th layer.

    python3 research/sortnet/scan.py --outer DIR/n16_* --inner DIR/n14_* --top 12 --out scan30.tsv

For every (outer, inner) pair of symmetric part prefixes, build nest(outer, inner) (outer's top
half, then inner, then outer's bottom half), run `sortnet search prefix ... --beam B --keep 1`,
and record |outputs| after 5 and 6 layers. Smaller is better: it is the number of vectors the
SAT suffix must sort (Wang 2025 uses the same objective).
"""
import argparse, glob, os, re, subprocess
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def outputs_of(name):
    m = re.search(r"_o(\d+)\.txt$", name)
    return int(m.group(1)) if m else 10**9


def run(job):
    outer, inner, beam = job
    spec = f"nest:file:{outer}+file:{inner}"
    p = subprocess.run([BIN, "search", "prefix", spec, "--beam", str(beam), "--keep", "1", "--threads", "1"],
                       capture_output=True, text=True)
    base = re.search(r"outputs=(\d+)", p.stdout)
    best = re.search(r"#0: outputs=(\d+)", p.stdout)
    return (int(best.group(1)) if best else 10**9, int(base.group(1)) if base else 10**9, outer, inner)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--outer", nargs="+", required=True)
    ap.add_argument("--inner", nargs="+", required=True)
    ap.add_argument("--top", type=int, default=12, help="use the best TOP files of each list")
    ap.add_argument("--beam", type=int, default=64)
    ap.add_argument("--jobs", type=int, default=1)
    ap.add_argument("--out", default=None)
    a = ap.parse_args()
    outers = sorted(a.outer, key=outputs_of)[: a.top]
    inners = sorted(a.inner, key=outputs_of)[: a.top]
    jobs = [(o, i, a.beam) for o in outers for i in inners]
    with ThreadPoolExecutor(a.jobs) as ex:
        res = sorted(ex.map(run, jobs))
    lines = [f"{l6}\t{l5}\t{o}\t{i}" for l6, l5, o, i in res]
    print("out6\tout5\touter\tinner")
    print("\n".join(lines[:20]))
    if a.out:
        with open(a.out, "w") as f:
            f.write("out6\tout5\touter\tinner\n" + "\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
