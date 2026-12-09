#!/usr/bin/env python3
"""Width oracle per code point: Python wcwidth (requirements.txt) on every code
point (surrogates excluded), alone and in the contexts that exercise each width
table (VS16, VS15, spacing marks, viramas, emoji modifiers, ZWJ, regional
indicators).

    python3 -I wcwidth_codepoints.py > wcwidth_codepoints.txt

Run-length encoded: `FIRST LAST v1 v2 ... v10` (hex range, then the values that
every code point in the range has). Contexts, with c the code point:
  wcwidth(c)  wcwidth(c, amb=2)  wcswidth(c+VS16)  wcswidth(c+VS15)
  wcswidth("a"+c)  wcswidth(KA+c+KA)  wcswidth(KA+VIRAMA+c)  wcswidth(c+U+1F3FB)
  wcswidth(c+ZWJ+"b")  wcswidth(U+1F1F0+c)
"""
import sys

import wcwidth

assert wcwidth.list_versions()[-1] == "17.0.0", wcwidth.list_versions()
ww, sw = wcwidth.wcwidth, wcwidth.wcswidth
KA, VIRAMA = "क", "्"


def row(c):
    s = chr(c)
    return (ww(s), ww(s, ambiguous_width=2), sw(s + "️"), sw(s + "︎"), sw("a" + s),
            sw(KA + s + KA), sw(KA + VIRAMA + s), sw(s + "\U0001F3FB"), sw(s + "‍b"),
            sw("\U0001F1F0" + s))


out = []
start, prev = None, None
for c in list(range(0xD800)) + list(range(0xE000, 0x110000)):
    r = row(c)
    if r != prev or c != last + 1:
        if prev is not None:
            out.append("%04X %04X %s" % (start, last, " ".join(map(str, prev))))
        start, prev = c, r
    last = c
out.append("%04X %04X %s" % (start, last, " ".join(map(str, prev))))
sys.stdout.write("\n".join(out) + "\n")
