#!/usr/bin/env python3
"""Writes the differential corpus: every IdnaTestV2.txt source, then `a<c>z` for
every code point and `<c>` alone for the BMP, one per line (no surrogates, no
line breaks). Usage: corpus.py IDNATESTV2 OUT"""
import re
import sys


def unesc(s):
    s = re.sub(r"\\u([0-9A-Fa-f]{4})", lambda m: chr(int(m.group(1), 16)), s)
    return re.sub(r"\\x\{([0-9A-Fa-f]+)\}", lambda m: chr(int(m.group(1), 16)), s)


out, seen = [], set()


def add(s):
    if s in seen or "\n" in s or "\r" in s or any(0xD800 <= ord(c) < 0xE000 for c in s):
        return
    seen.add(s)
    out.append(s)


for line in open(sys.argv[1], encoding="utf-8"):
    line = line.split("#", 1)[0]
    if line.strip():
        src = line.split(";")[0].strip()
        add("" if src == '""' else unesc(src))
for cp in range(0x80, 0x110000):
    if not 0xD800 <= cp < 0xE000:
        add("a" + chr(cp) + "z")
        if cp < 0x10000:
            add(chr(cp))
open(sys.argv[2], "w", encoding="utf-8").write("\n".join(out) + "\n")
print(f"corpus: {len(out)} inputs -> {sys.argv[2]}")
