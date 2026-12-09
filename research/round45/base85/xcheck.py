#!/usr/bin/env python3
# Cross-check gen.go's Ascii85 encodings against Python base64.a85encode (the
# gate oracle). They must be byte-identical for every input, which corroborates
# the encoder with a second independent implementation. Run: python3 -I xcheck.py
import base64
import os

HERE = os.path.dirname(__file__)
agree = total = 0
disagree = []
with open(os.path.join(HERE, "go_enc.tsv")) as f:
    for line in f:
        h, go = line.rstrip("\n").split("\t") if "\t" in line else (line.rstrip("\n"), "")
        py = base64.a85encode(bytes.fromhex(h)).decode("ascii")
        total += 1
        if go == py:
            agree += 1
        else:
            disagree.append((h, py, go))

print(f"go-crosscheck: {agree}/{total} Ascii85 encodings identical between Go encoding/ascii85 and Python base64.a85")
if disagree:
    for h, py, go in disagree[:10]:
        print(f"  {h}: py={py!r} go={go!r}")
    raise SystemExit(1)
