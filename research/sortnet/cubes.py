#!/usr/bin/env python3
"""Split a "prefix + SAT-chosen next layer" instance into cubes on one channel's partner.

    python3 research/sortnet/cubes.py PARTIAL.txt CHANNEL OUTDIR [--depth 8] [--timeout 1800] > jobs.tsv

PARTIAL.txt is a prefix whose last layer is partial (possibly empty: `[]`), meant for
`solve.py ... --enc-flags=--merge-last`. For prefix channel c = CHANNEL (free in that layer), the
first SAT layer either leaves c idle or compares it with some free channel p, with c taking the
min or the max. Each case becomes one cube file: the partial layer plus that comparator and its
mirror image (reflection-symmetric suffixes only), or the `--idle c` flag. The cubes cover the
whole instance, so the instance is UNSAT iff every cube is UNSAT. Prints a batch.py job list.

A comparator that never exchanges anything on the prefix outputs is the idle case, and one that
always exchanges is a wire crossing (the idle case with two channels renamed, which keeps the
reflection symmetry); both are covered by the idle cube and skipped.
"""
import argparse, ast, os, subprocess, tempfile
import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("partial")
    ap.add_argument("channel", type=int)
    ap.add_argument("outdir")
    ap.add_argument("--depth", type=int, default=8)
    ap.add_argument("--timeout", type=int, default=1800)
    a = ap.parse_args()
    rows = [l.strip() for l in open(a.partial) if l.startswith("[")]
    layers = [ast.literal_eval(r.replace(")(", "),(")) if r != "[]" else [] for r in rows]
    n = 1 + max(max(i, j) for l in layers for i, j in l)
    head, last = rows[:-1], layers[-1]
    used = {x for cmp in last for x in cmp}
    r = lambda x: n - 1 - x
    c = a.channel
    assert c not in used, "channel already used by the partial layer"
    os.makedirs(a.outdir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        dump = os.path.join(tmp, "o.u64")
        subprocess.run([BIN, "search", "dump", "file:" + a.partial, "--out", dump], check=True,
                       capture_output=True)
        outv = np.fromfile(dump, dtype="<u8")
    bit = lambda x: (outv >> np.uint64(x)) & np.uint64(1)

    def acts(lo, hi):
        """the comparator (min -> lo, max -> hi) both exchanges and keeps some output"""
        a_, b_ = bit(lo), bit(hi)
        return bool(np.any(a_ & ~b_ & np.uint64(1))) and bool(np.any(~a_ & b_ & np.uint64(1)))

    stem = os.path.splitext(os.path.basename(a.partial))[0]
    jobs = []
    # c idle (and its mirror)
    jobs.append((a.partial, f"--merge-last --idle {c}"))
    for p in range(n):
        if p == c or p in used:
            continue
        for lo, hi in ((c, p), (p, c)):  # (min channel, max channel)
            mirror = (r(hi), r(lo))
            extra = [(lo, hi)] if mirror == (lo, hi) else [(lo, hi), mirror]
            chans = [x for cmp in extra for x in cmp]
            if len(set(chans)) != len(chans) or used & set(chans):
                continue  # the comparator and its mirror image would share a channel
            if not acts(lo, hi):
                continue  # never or always exchanges: covered by the idle cube
            layer = sorted(last + extra, key=lambda t: min(t))
            path = os.path.join(a.outdir, f"{stem}_c{c}_{lo}-{hi}.txt")
            with open(path, "w") as f:
                f.write(f"# {a.partial} + cube: ({lo},{hi}) min->{lo}, max->{hi}, with its mirror\n")
                f.write("\n".join(head + ["[" + ",".join(f"({i},{j})" for i, j in layer) + "]"]) + "\n")
            jobs.append((path, "--merge-last"))
    for path, flags in jobs:
        print(f"{path}\t{a.depth}\t{flags}\t{a.timeout}")


if __name__ == "__main__":
    main()
