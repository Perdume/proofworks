"""datefmt oracle: CPython datetime.strftime (pinned line in scripts/oracle-pins.env).

  python3 -I probe.py CONTEXTS PATTERNS > out.tsv

The datetime is aware (zoneinfo, the system tz database), with microsecond
precision: CPython itself expands %f, %z, %:z and %Z, everything else goes to
the C library's strftime.

Whether Dublin's summer or its winter is the daylight saving time depends on
how the tz database was built (rearguard or IANA's main form), and %s prints
that flag. Here it is the summer, on either.
"""
import sys
from datetime import datetime
from zoneinfo import ZoneInfo


def unesc(s):
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            i += 1
            d = s[i]
            out.append({"t": "\t", "n": "\n", "r": "\r"}.get(d, d))
        else:
            out.append(c)
        i += 1
    return "".join(out)


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


class Zone(ZoneInfo):
    def dst(self, dt):
        # Dublin has been on UTC in winter and UTC+1 in summer since 1972.
        return self.utcoffset(dt) if self.key == "Europe/Dublin" else super().dst(dt)


ctx = [l.rstrip("\n").split("\t") for l in open(sys.argv[1], encoding="utf-8") if l.strip()]
dts = [datetime.fromtimestamp(int(s), Zone(z)).replace(microsecond=int(ns) // 1000) for _, s, ns, z, _ in ctx]
out = []
for line in open(sys.argv[2], encoding="utf-8"):
    p = unesc(line.rstrip("\n"))
    fields, errs = [], 0
    for d in dts:
        try:
            fields.append(esc(d.strftime(p)))
        except (ValueError, UnicodeError, OverflowError):
            errs += 1
            fields.append("!ERR format")
    out.append("!ERR pattern" if errs == len(dts) else "\t".join(fields))
sys.stdout.write("\n".join(out) + "\n")
