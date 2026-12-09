#!/usr/bin/env python3
"""Build a prefix whose last layer is partial, for `solve.py ... --enc-flags=--merge-last`.

    python3 research/sortnet/partial.py SPEC OUT.txt --keep 4          # intersection of the top 4 greedy layers
    python3 research/sortnet/partial.py SPEC OUT.txt --fixed "1,4;2,22" # exactly these comparators

SPEC is a `sortnet search prefix` spec of the first layers (e.g. `nest:file:A+file:B`). With
--keep K, the greedy beam (`sortnet search prefix --beam 64`) proposes the next layer and only the
comparators shared by its K best proposals are kept. With --fixed, the given comparators (and
nothing else) form the new layer. Encoding the result with `--merge-last` lets the SAT solver
fill the rest of that layer instead of trusting the greedy choice: the first suffix layer may
only use channels the partial layer leaves idle, and decode folds it back into that layer, so
the total depth is prefix depth + suffix depth - 1.
"""
import argparse, ast, glob, os, re, shutil, subprocess, tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("spec")
    ap.add_argument("out")
    ap.add_argument("--keep", type=int, default=4)
    ap.add_argument("--beam", type=int, default=64)
    ap.add_argument("--fixed", default=None, help='comparators "i,j;k,l;..." (prefix channels)')
    a = ap.parse_args()
    tmp = tempfile.mkdtemp(prefix="sortnet-partial-")
    try:
        p = subprocess.run([BIN, "search", "prefix", a.spec, "--beam", str(a.beam), "--keep", str(a.keep),
                            "--out", tmp], capture_output=True, text=True, check=True)
        proposals, outs = [], []
        for line in p.stdout.splitlines():
            m = re.search(r"#\d+: outputs=(\d+) .*layer\(\d+ cmp\)=(\[.*\])", line)
            if m:
                outs.append(int(m.group(1)))
                proposals.append(set(ast.literal_eval(m.group(2))))
        first = sorted(glob.glob(os.path.join(tmp, "p00_*.txt")))[0]
        rows = [l for l in open(first).read().splitlines() if l.startswith("[")][:-1]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if a.fixed:
        layer = sorted(tuple(int(x) for x in c.split(",")) for c in a.fixed.split(";") if c)
        how = f"fixed comparators {layer}"
    else:
        layer = sorted(set.intersection(*proposals))
        how = f"intersection of the top {len(proposals)} greedy layers (outputs {outs})"
    rows.append("[" + ",".join(f"({i},{j})" for i, j in layer) + "]")
    with open(a.out, "w") as f:
        f.write(f"# {a.spec} + partial layer: {how}\n" + "\n".join(rows) + "\n")
    o = subprocess.run([BIN, "search", "outputs", a.out], capture_output=True, text=True).stdout.strip()
    print(f"{a.out}: {len(layer)} comparators in the partial layer; {o}")


if __name__ == "__main__":
    main()
