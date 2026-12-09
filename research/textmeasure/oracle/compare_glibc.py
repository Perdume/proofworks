#!/usr/bin/env python3
"""Where glibc wcwidth(3) and Python wcwidth (= textmeasure char_width) differ.

    python3 -I compare_glibc.py glibc.txt WCWIDTH_CODEPOINTS DATA_DIR

WCWIDTH_CODEPOINTS is crates/textmeasure/tests/data/wcwidth_codepoints.txt,
DATA_DIR the Unicode 17.0 files (../fetch.sh). Prints counts by (glibc,
wcwidth) pair and Unicode 17.0 general category, with examples.
"""
import collections
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import ucd  # noqa: E402


def load(path, col):
    out = {}
    for line in open(path):
        f = line.split()
        lo, hi, v = int(f[0], 16), int(f[1], 16), int(f[2 + col])
        for c in range(lo, hi + 1):
            out[c] = v
    return out


gc = ucd.general_category(os.path.join(sys.argv[3], "DerivedGeneralCategory.txt"))
glibc = load(sys.argv[1], 0)
ours = load(sys.argv[2], 0)
pairs = collections.Counter()
examples = collections.defaultdict(list)
for c, g in glibc.items():
    o = ours[c]
    if g != o:
        cat = gc(c)
        pairs[(g, o, cat)] += 1
        if len(examples[(g, o, cat)]) < 4:
            examples[(g, o, cat)].append("U+%04X" % c)
total = sum(pairs.values())
assigned = sum(n for (g, o, cat), n in pairs.items() if cat != "Cn")
newer = sum(n for (g, o, cat), n in pairs.items() if cat != "Cn" and g == -1)
print(f"code points where glibc wcwidth(3) and wcwidth 0.8.3 differ: {total}")
print(f"  of them assigned in Unicode 17.0: {assigned} ({newer} that glibc calls unprintable, -1)")
for (g, o, cat), n in pairs.most_common():
    print(f"  glibc {g:>2}  wcwidth {o:>2}  {cat}  {n:>6}  e.g. {' '.join(examples[(g, o, cat)])}")
