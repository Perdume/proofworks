#!/usr/bin/env python3
"""Run all eleven oracles over the generated sets and the real producer corpus,
and write (or check) crates/multiguard/tests/data/oracle-record.tsv.

  record.py [--r N] [--r-start S] [--write FILE] [--check FILE]

Record lines: `<case id> \\t <digest>=<oracle letters> ...` under `@<set> <start> <count>`
headers; E=<letters> lists the oracles that refused the body. The digest is the
run.py's digest() of the normalized view.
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
from run import ORACLES, digest, norm, run_all  # noqa: E402

LETTER = {"go-reader": "g", "go-form": "G", "starlette": "s", "werkzeug": "w", "django": "d", "busboy": "b",
          "formidable": "f", "undici": "u", "multer": "m", "rack": "r", "php": "p"}
REAL = os.path.join(ROOT, "crates/multiguard/corpus/real/producers.tsv")


def export(r, r_start, path):
    subprocess.run(["cargo", "build", "-q", "--release", "-p", "multiguard", "--example", "corpus"], cwd=ROOT, check=True)
    exe = os.path.join(ROOT, "target/release/examples/corpus")
    subprocess.run([exe, "export", path, str(r), str(r_start)], check=True)
    sets = []  # (set, index, case_id, ct_hex, body_hex)
    for ln in open(path):
        tag, cid, cth, bh = ln.rstrip("\n").split("\t")
        sets.append((tag[0], int(tag[1:]), cid, cth, bh))
    if r_start == 0:
        for i, ln in enumerate(open(REAL)):
            prod, form, cth, bh = ln.rstrip("\n").split("\t")
            sets.append(("p", i, f"{prod}:{form}", cth, bh))
    return sets


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--r", type=int, default=20000)
    ap.add_argument("--r-start", type=int, default=0)
    ap.add_argument("--write")
    ap.add_argument("--check")
    a = ap.parse_args()
    with tempfile.TemporaryDirectory() as td:
        cases = export(a.r, a.r_start, os.path.join(td, "cases.tsv"))
    lines = [f"{s}{i}\t{cth}\t{bh}\n" for s, i, _, cth, bh in cases]
    t0 = time.time()
    views = run_all(lines)
    print(f"{len(cases)} cases x {len(views)} oracles in {time.time() - t0:.0f}s", file=sys.stderr)
    out = ["# multiguard oracle record v1: <case id> \\t <view digest>=<oracle letters> ... (E = refused)",
           "# oracles: " + " ".join(f"{LETTER[o]}={o}" for o in ORACLES),
           "# regenerate: research/multiguard/record.py --write crates/multiguard/tests/data/oracle-record.tsv"]
    cur = None
    splits = 0
    for s, i, cid, _, _ in cases:
        if s != cur:
            cur = s
            n = sum(1 for c in cases if c[0] == s)
            out.append(f"@{s} {i} {n}")
        groups = {}
        for o in ORACLES:
            d = digest(norm(views[o][f"{s}{i}"]))
            groups.setdefault(d, []).append(LETTER[o])
        if len(groups) > 2 or "E" in groups and len(groups) > 1:
            splits += 1
        g = " ".join(f"{d}={''.join(ls)}" for d, ls in sorted(groups.items(), key=lambda kv: kv[1][0]))
        out.append(f"{cid}\t{g}")
    text = "\n".join(out) + "\n"
    print(f"{len(cases)} cases recorded", file=sys.stderr)
    if a.write:
        open(a.write, "w").write(text)
    if a.check:
        old = [ln for ln in open(a.check).read().splitlines() if not ln.startswith("#")]
        new = [ln for ln in text.splitlines() if not ln.startswith("#")]
        if old != new:
            diff = [(o, n) for o, n in zip(old, new) if o != n][:10]
            for o, n in diff:
                print(f"- {o}\n+ {n}", file=sys.stderr)
            sys.exit(f"record differs from {a.check} ({sum(1 for o, n in zip(old, new) if o != n)} lines; oracle drift?)")
        print(f"record reproduces {a.check} line for line", file=sys.stderr)
    if not a.write and not a.check:
        sys.stdout.write(text)


if __name__ == "__main__":
    main()
