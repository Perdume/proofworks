# Python `regex` (PyPI) \X. Input: hex code points per line; output: code point length of each cluster.
import sys, regex
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    s = "".join(chr(int(h, 16)) for h in line.split())
    print(" ".join(str(len(g)) for g in regex.findall(r"\X", s)))
