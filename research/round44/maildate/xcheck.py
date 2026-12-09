#!/usr/bin/env python3
# Cross-check gen.go's output against the Python gold oracle on the subset where
# Go net/mail is faithful: a valid day-of-week and a numeric ±HHMM offset
# (4 digits, not -0000). Run with: python3 -I xcheck.py
import os
import re
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime

HERE = os.path.dirname(__file__)
EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)
DOW = ("mon,", "tue,", "wed,", "thu,", "fri,", "sat,", "sun,")


def py_unix(s):
    try:
        d = parsedate_to_datetime(s)
    except Exception:
        return None
    if d.tzinfo is None:
        d = d.replace(tzinfo=timezone.utc)
    return int((d - EPOCH).total_seconds())


with open(os.path.join(HERE, "inputs.txt")) as f:
    inputs = [line.rstrip("\n") for line in f]

go = {}
with open(os.path.join(HERE, "go_out.tsv")) as f:
    for line in f:
        i, v = line.rstrip("\n").split("\t")
        go[int(i)] = v

num_zone = re.compile(r"[+\-]\d{4}$")
checked = agree = 0
disagree = []
for i, s in enumerate(inputs):
    toks = s.split()
    if len(toks) < 2:
        continue
    # faithful subset: valid day-of-week prefix + trailing numeric offset != -0000
    if toks[0].lower() not in DOW:
        continue
    if not num_zone.search(toks[-1]) or toks[-1] == "-0000":
        continue
    pu = py_unix(s)
    gv = go.get(i, "ERR")
    if pu is None or gv == "ERR":
        continue  # Go is stricter; only compare where BOTH parse.
    checked += 1
    if int(gv) == pu:
        agree += 1
    else:
        disagree.append((s, pu, gv))

print(f"go-crosscheck: {agree}/{checked} cases where Go net/mail also parses agree on the instant "
      f"(Go is stricter and rejects the rest; it is not the gate oracle)")
if disagree:
    print(f"  {len(disagree)} VALUE conflicts (first 10):")
    for s, pu, gv in disagree[:10]:
        print(f"    {s!r} py={pu} go={gv}")
    raise SystemExit(1)
