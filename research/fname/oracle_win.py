#!/usr/bin/env python3
"""Windows name rules: fname against Python 3.13's ntpath (os.path.isreserved).

Usage: oracle_win.py DUMP.jsonl

Each line of DUMP is {"name": ..., "reserved": bool} where "reserved" is fname's verdict
for Os::Windows with the length, empty-name and dot-name rows left out (ntpath does not
check those). ntpath._isreservedname is the per-component check behind
os.path.isreserved: trailing dot or space, the characters * ? " < > / \\ : | and 0-31,
and the device names CON PRN AUX NUL CONIN$ CONOUT$ COM1-9 COM¹²³ LPT1-9 LPT¹²³ (also
with an extension). Run with -I so nothing from the working directory is imported.
"""
import json
import ntpath
import sys

check = getattr(ntpath, "_isreservedname", None)
if check is None:
    sys.exit("oracle_win: this Python has no ntpath._isreservedname (needs 3.13+)")

total = agree = reserved = 0
bad = []
with open(sys.argv[1], encoding="utf-8") as f:
    for line in f:
        row = json.loads(line)
        name, ours = row["name"], row["reserved"]
        theirs = bool(check(name))
        total += 1
        reserved += theirs
        if theirs == ours:
            agree += 1
        elif len(bad) < 10:
            bad.append((name, ours, theirs))
if bad:
    for name, ours, theirs in bad:
        print(f"oracle_win: MISMATCH {name!r}: fname {ours}, ntpath {theirs}")
    sys.exit(1)
print(f"oracle_win: {agree}/{total} names agree with Python {sys.version.split()[0]} ntpath "
      f"({reserved} refused, {total - reserved} accepted)")
