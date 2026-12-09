#!/usr/bin/env python3
# Oracle + corpus generator for crates/maildate. Run with: python3 -I gen.py
#
# Gold oracle: CPython email.utils.parsedate_to_datetime (RFC 5322 §3.3/§4.3,
# faithful to the obsolete-zone table). The instant is computed tz-independently
# (a -0000 / unrecognized zone yields a naive datetime, which we read as UTC and
# report offset = None, exactly as maildate does). Emits
# crates/maildate/tests/corpus.rs and inputs.txt (for the Go cross-check).
import os
import random
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime

HERE = os.path.dirname(__file__)
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, "crates", "maildate", "tests", "corpus.rs")
INPUTS = os.path.join(HERE, "inputs.txt")

EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)


def oracle(s):
    try:
        d = parsedate_to_datetime(s)
    except Exception:
        return None
    if d.tzinfo is None:
        d2 = d.replace(tzinfo=timezone.utc)  # -0000 / unknown zone == UTC
        off = None
    else:
        d2 = d
        off = int(d.utcoffset().total_seconds())
    unix = int((d2 - EPOCH).total_seconds())
    return (unix, off)


DOW = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
LONGMON = ["January", "February", "March", "April", "May", "June", "July",
           "August", "September", "October", "November", "December"]
ZONES = ["UT", "GMT", "UTC", "Z", "EST", "EDT", "CST", "CDT", "MST", "MDT",
         "PST", "PDT", "AST", "ADT",
         "+0000", "-0000", "+0100", "-0500", "+0530", "-0700", "+1200", "-1200",
         "+1400", "-1400", "+05", "-05", "+0575", "+2400", "-2400", "+9999",
         "FOO", "A", "J", "est", "gmt", "z"]

inputs = []


def add(s):
    inputs.append(s)


# --- structured valid-ish ---
for mi, m in enumerate(MON):
    add(f"{DOW[mi % 7]}, 0{(mi % 9) + 1} {m} 2006 15:04:05 +0000")
    add(f"{(mi % 28) + 1} {m} 2006 09:08:07 GMT")
    add(f"{(mi % 28) + 1} {LONGMON[mi]} 1999 23:59:59 -0500")
    add(f"{m.lower()} {(mi % 28) + 1} 2006 00:00:00 +0000")   # month/day swap form
    add(f"{m.upper()} {(mi % 28) + 1} 2006 00:00:00 +0000")

# day-of-week handling
for d in ["Mon,", "Mon", "Monday,", "Xyz,", "Sun"]:
    add(f"{d} 02 Jan 2006 15:04:05 +0000")

# 2-digit / 3-digit / 4-digit years
for yy in ["00", "49", "50", "68", "69", "70", "99", "100", "999", "1970", "2024", "9999"]:
    add(f"1 Jan {yy} 00:00:00 +0000")

# zones
for z in ZONES:
    add(f"Tue, 11 Nov 2025 09:08:07 {z}")

# seconds optional + single digit + '.' separator
add("1 Jan 2020 1:2 +0000")
add("1 Jan 2020 01:02 +0000")
add("1 Jan 2020 00.00.00 +0000")
add("1 Jan 2020 00.00 +0000")

# RFC 850 deprecated DD-Mon-YY
add("Monday, 06-Nov-94 08:49:37 GMT")
add("06-Nov-94 08:49:37 GMT")
add("Sun, 06-Nov-1994 08:49:37 +0000")

# comments / FWS
add("Mon, 02 Jan 2006 15:04:05 +0000 (UTC)")
add("Mon, 02 Jan 2006 15:04:05 +0000 (this is a (nested) comment)")
add("(leading)Mon, 02 Jan 2006 15:04:05 +0000")
add("  Mon, 02 Jan 2006 15:04:05 +0000  ")
add("Mon,\t02 Jan 2006   15:04:05  +0000")

# merged time+tz
add("Mon, 02 Jan 2006 15:04:05-0700")
add("02 Jan 2006 15:04:05+0530")

# calendar edges
for de in ["31 Dec 2006 23:59:59 +0000", "32 Dec 2006 00:00:00 +0000",
           "30 Feb 2006 00:00:00 +0000", "29 Feb 2004 00:00:00 +0000",
           "29 Feb 2001 00:00:00 +0000", "00 Jan 2006 00:00:00 +0000",
           "1 Jan 2006 24:00:00 +0000", "1 Jan 2006 23:59:60 +0000",
           "1 Jan 2006 23:60:00 +0000", "1 Foo 2006 00:00:00 +0000"]:
    add(de)

# junk / structural invalid
for j in ["", "   ", "not a date", "Mon", "Mon, 02 Jan", "2 Jan 2006",
          "2 Jan 2006 15:04", "Jan 2 2006 15:04:05 +0000",
          "1 1 2006 00:00:00 +0000", "+0000", "2006-01-02T15:04:05Z",
          "Mon, 02 Jan 2006 15:04:05", "x, y z w v u"]:
    add(j)

# --- randomized valid datetimes in varied formats ---
rng = random.Random(0x5052_4F4F_4601)
for _ in range(6000):
    y = rng.randint(1, 9999)
    mo = rng.randint(1, 12)
    # day valid for month (simple, avoid invalids here)
    maxd = [31, 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28,
            31, 30, 31, 30, 31, 31, 30, 31, 30, 31][mo - 1]
    d = rng.randint(1, maxd)
    hh, mm, ss = rng.randint(0, 23), rng.randint(0, 59), rng.randint(0, 59)
    z = rng.choice(ZONES)
    dow = rng.choice(DOW)
    mon = rng.choice([MON[mo - 1], MON[mo - 1].lower(), MON[mo - 1].upper(), LONGMON[mo - 1]])
    yy = str(y) if rng.random() < 0.7 else f"{y % 100:02d}"
    dd = f"{d:02d}" if rng.random() < 0.5 else str(d)
    use_dow = rng.random() < 0.6
    use_sec = rng.random() < 0.8
    tm = f"{hh:02d}:{mm:02d}:{ss:02d}" if use_sec else f"{hh:02d}:{mm:02d}"
    parts = []
    if use_dow:
        parts.append(dow + ",")
    parts += [dd, mon, yy, tm, z]
    add(" ".join(parts))

# dedupe, keep order
seen = set()
cases = []
for s in inputs:
    if s in seen:
        continue
    seen.add(s)
    cases.append((s, oracle(s)))


def rs(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


rejected = sum(1 for _, v in cases if v is None)
naive = sum(1 for _, v in cases if v is not None and v[1] is None)

with open(INPUTS, "w") as f:
    for s, _ in cases:
        f.write(s + "\n")

with open(OUT, "w") as f:
    f.write("// @generated by research/round44/maildate/gen.py — do not edit.\n")
    f.write("// Oracle: CPython email.utils.parsedate_to_datetime (RFC 5322 §3.3/§4.3).\n")
    f.write(f"// {len(cases)} cases ({rejected} rejected, {naive} accepted with unknown zone).\n\n")
    f.write("/// (input, Some((unix, Some(offset_s) | None)) | None if Python rejects it)\n")
    f.write("pub static CASES: &[(&str, Option<(i64, Option<i32>)>)] = &[\n")
    for s, v in cases:
        if v is None:
            rhs = "None"
        else:
            unix, off = v
            offs = f"Some({off})" if off is not None else "None"
            rhs = f"Some(({unix}, {offs}))"
        f.write(f"    ({rs(s)}, {rhs}),\n")
    f.write("];\n")

print(f"wrote {len(cases)} cases ({rejected} rejected, {naive} unknown-zone) to {OUT}")
