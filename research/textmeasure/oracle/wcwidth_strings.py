#!/usr/bin/env python3
"""Width oracle for strings: Python wcwidth (requirements.txt) on corpus.txt.

    python3 -I wcwidth_strings.py < corpus.txt > wcwidth_strings.txt

Each output line: wcswidth(s), wcswidth(s, ambiguous_width=2), and wcswidth of s
with C0/C1 controls removed (what width(s, control_codes='ignore') computes for
text without escape sequences).
"""
import sys

import wcwidth

assert wcwidth.list_versions()[-1] == "17.0.0", wcwidth.list_versions()
CONTROLS = str.maketrans("", "", "".join(map(chr, list(range(0x20)) + list(range(0x7F, 0xA0)))))
out = []
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    s = "".join(chr(int(h, 16)) for h in line.split())
    out.append("%d %d %d" % (wcwidth.wcswidth(s), wcwidth.wcswidth(s, ambiguous_width=2),
                             wcwidth.wcswidth(s.translate(CONTROLS))))
sys.stdout.write("\n".join(out) + "\n")
