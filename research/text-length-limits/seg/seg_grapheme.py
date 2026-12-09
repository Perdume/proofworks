# Python `grapheme` (PyPI) graphemes().
import sys, grapheme
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    s = "".join(chr(int(h, 16)) for h in line.split())
    print(" ".join(str(len(g)) for g in grapheme.graphemes(s)))
