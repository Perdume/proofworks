#!/usr/bin/env python3
"""croniter adapter for the cronspec stdin protocol.

stdin:  zone \t expression \t start (unix s) \t n   (one case per line)
stdout: the first n runs strictly after start, unix seconds, space separated;
        `!error <message>` when the expression is rejected; a run list followed by
        `!throw:<what>` when the library raised while iterating (no further run found).
Usage:  PYTHONPATH=<dir containing croniter> croniter_adapter.py
"""
import datetime as dt
import sys
from zoneinfo import ZoneInfo

from croniter import croniter

for line in sys.stdin:
    zone, expr, start, n = line.rstrip("\n").split("\t")
    tz = ZoneInfo(zone)
    base = dt.datetime.fromtimestamp(int(start), tz)
    try:
        it = croniter(expr, base)
    except Exception as e:
        print("!error " + " ".join(str(e).split())[:120], flush=True)
        continue
    out = []
    try:
        for _ in range(int(n)):
            out.append(str(int(it.get_next(float))))
    except Exception as e:
        out.append("!throw:" + type(e).__name__)
    print(" ".join(out), flush=True)
