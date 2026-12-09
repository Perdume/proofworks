#!/usr/bin/env python3
"""GraphemeBreakTest.txt -> two files: hex code points per case, and the expected
code point length of each cluster (the format of compare.py).

    gbt.py GraphemeBreakTest.txt HEX_OUT REF_OUT
"""
import sys

src, hex_out, ref_out = sys.argv[1:4]
with open(hex_out, "w") as h, open(ref_out, "w") as r:
    for line in open(src, encoding="utf-8"):
        line = line.split("#")[0].strip()
        if not line:
            continue
        toks = line.split()
        h.write(" ".join(t for t in toks if t not in ("÷", "×")) + "\n")
        lens, n = [], 0
        for t in toks[1:]:
            if t == "÷":
                lens.append(n)
                n = 0
            elif t != "×":
                n += 1
        r.write(" ".join(map(str, lens)) + "\n")
