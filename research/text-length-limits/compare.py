#!/usr/bin/env python3
"""Compare grapheme segmentations: compare.py [--examples] REF CAND CORPUS [NAME].

REF and CAND hold, per corpus line, the code point length of each cluster. Prints
how many lines differ; with --examples also the three shortest differing inputs.
"""
import sys

args = sys.argv[1:]
examples = args[:1] == ["--examples"]
args = args[1:] if examples else args
ref, cand, corpus = (open(p, encoding="utf-8").read().split("\n") for p in args[:3])
name = args[3] if len(args) > 3 else args[1]
lines = [l.strip() for l in corpus if l.strip() and not l.startswith("#")]
lines = [l.split("\t")[0] for l in lines]
ref = [r for r in ref if r != ""]
cand = cand[: len(lines)]
if len(ref) != len(lines) or len(cand) != len(lines):
    sys.exit(f"compare: {name}: {len(lines)} inputs, {len(ref)} reference lines, {len(cand)} candidate lines")


def split(hexes, lens):
    cps, out, i = hexes.split(), [], 0
    for n in map(int, lens.split()):
        out.append(" ".join(cps[i : i + n]))
        i += n
    return " | ".join(out)


diff = [(len(l.split()), l, r, c) for l, r, c in zip(lines, ref, cand) if r.strip() != c.strip()]
print(f"{name}: {len(diff)} of {len(lines)} differ")
for _, l, r, c in sorted(diff)[: 3 if examples else 0]:
    print(f"  reference {split(l, r)}\n  {name:9} {split(l, c)}")
