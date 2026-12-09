#!/usr/bin/env python3
"""Browser vs Python on every IdnaTestV2.txt source (the CANDIDATES-10 PoC, corrected).

Usage: parity_python.py IDNAGUARD_BIN IDNATESTV2

"browser" is the WHATWG URL Standard domain parser (idnaguard `batch browser`):
ASCII input passes lowercased. "uts46" is plain UTS #46 ToASCII with the URL
flags (idnaguard `batch uts46`), the definition the round-10 probe assumed.
For each pair it counts: both accept but produce different ASCII (silent
mis-resolution), browser accepts / Python rejects, browser rejects / Python accepts.
"""
import re
import subprocess
import sys

import idna

BIN, TESTFILE = sys.argv[1], sys.argv[2]


def unesc(s):
    s = re.sub(r"\\u([0-9A-Fa-f]{4})", lambda m: chr(int(m.group(1), 16)), s)
    return re.sub(r"\\x\{([0-9A-Fa-f]+)\}", lambda m: chr(int(m.group(1), 16)), s)


srcs, seen = [], set()
for line in open(TESTFILE, encoding="utf-8"):
    line = line.split("#", 1)[0]
    if not line.strip():
        continue
    s = line.split(";")[0].strip()
    s = "" if s == '""' else unesc(s)
    if s in seen or any(0xD800 <= ord(c) < 0xE000 for c in s):
        continue
    seen.add(s)
    srcs.append(s)


def run(profile):
    r = subprocess.run([BIN, "batch", profile], input=("\n".join(srcs) + "\n").encode(),
                       capture_output=True, check=True)
    return [(l.split("\t", 1)[1].lower() if l.startswith("OK") else None)
            for l in r.stdout.decode().split("\n")[:len(srcs)]]


def stdlib(s):
    try:
        return s.encode("idna").decode().lower()
    except Exception:
        return None


def idnalib(s):
    try:
        return idna.encode(s, uts46=True).decode().lower()
    except Exception:
        return None


theirs = {"stdlib s.encode('idna')": [stdlib(s) for s in srcs],
          "idna.encode(uts46=True)": [idnalib(s) for s in srcs]}
print(f"{len(srcs)} distinct sources (lone surrogates skipped)")
for prof in ("browser", "uts46"):
    mine = run(prof)
    print(f"{prof}: accepts {sum(1 for m in mine if m)}")
    for name, xs in theirs.items():
        silent = [(s, m, x) for s, m, x in zip(srcs, mine, xs) if m and x and m != x]
        a_r = sum(1 for m, x in zip(mine, xs) if m and not x)
        r_a = sum(1 for m, x in zip(mine, xs) if not m and x)
        print(f"  vs {name}: silent different domain {len(silent)}, "
              f"{prof} accepts/python rejects {a_r}, {prof} rejects/python accepts {r_a}")
        for s, m, x in silent[:4]:
            print(f"      {s!r}: {prof}={m} python={x}")
