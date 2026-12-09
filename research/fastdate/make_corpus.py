#!/usr/bin/env python3
"""Generates the RFC 3339 and HTTP-date conformance corpora used by
crates/fastdate/tests/conformance.rs and by the oracle harness (oracle/).

Labels come from this file's own strict validators, written from the RFC text and
independent of the Rust crate:
  * RFC 3339 section 5.6 ABNF, section 5.6 NOTE (lower-case t/z allowed), section 5.7
    (day of month per month/year; second 60 only at a real leap second: UTC 23:59:60
    on one of the 27 leap-second days);
  * RFC 9110 section 5.6.7 IMF-fixdate (case-sensitive, day name must match the date).
Expected instants of valid inputs come from Python's datetime (POSIX mapping for :60).

Output (TSV, UTF-8, one case per line):
  rfc3339: verdict  class  input  unix_secs  nanos
  httpdate: verdict  class  input  unix_secs
Usage: python3 make_corpus.py OUT_DIR   (deterministic, seed fixed)
"""
import datetime as dt
import random
import re
import sys

LEAP_DAYS = {(1972, 6, 30), (1972, 12, 31), (1973, 12, 31), (1974, 12, 31), (1975, 12, 31), (1976, 12, 31),
             (1977, 12, 31), (1978, 12, 31), (1979, 12, 31), (1981, 6, 30), (1982, 6, 30), (1983, 6, 30),
             (1985, 6, 30), (1987, 12, 31), (1989, 12, 31), (1990, 12, 31), (1992, 6, 30), (1993, 6, 30),
             (1994, 6, 30), (1995, 12, 31), (1997, 6, 30), (1998, 12, 31), (2005, 12, 31), (2008, 12, 31),
             (2012, 6, 30), (2015, 6, 30), (2016, 12, 31)}
assert len(LEAP_DAYS) == 27

RFC3339 = re.compile(r"([0-9]{4})-([0-9]{2})-([0-9]{2})[Tt]([0-9]{2}):([0-9]{2}):([0-9]{2})(\.[0-9]+)?([Zz]|[+-][0-9]{2}:[0-9]{2})\Z")
EPOCH = dt.datetime(1970, 1, 1)


def dim(y, m):
    if m == 2:
        return 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28
    return 30 if m in (4, 6, 9, 11) else 31


def rfc3339_check(s):
    """(valid, unix_secs, nanos) by the RFC text."""
    m = RFC3339.match(s)
    if not m:
        return False, None, None
    y, mo, d, h, mi, sec = (int(m.group(i)) for i in range(1, 7))
    frac, off = m.group(7), m.group(8)
    if not (1 <= mo <= 12 and 1 <= d <= dim(y, mo) and h <= 23 and mi <= 59 and sec <= 60):
        return False, None, None
    offmin = 0
    if off not in ("Z", "z"):
        oh, om = int(off[1:3]), int(off[4:6])
        if oh > 23 or om > 59:
            return False, None, None
        offmin = (oh * 60 + om) * (-1 if off[0] == "-" else 1)
    local = dt.datetime(y if y > 0 else 400, mo, d)  # no year 0 in Python: use 400, same 400-year cycle
    days = (local - EPOCH).days - (146097 if y == 0 else 0)
    secs = days * 86400 + h * 3600 + mi * 60 + sec - offmin * 60
    if sec == 60:
        utc_min = secs // 60 - 1  # the minute that holds the leap second
        u = EPOCH + dt.timedelta(minutes=utc_min)
        if not (u.hour == 23 and u.minute == 59 and (u.year, u.month, u.day) in LEAP_DAYS):
            return False, None, None
    nanos = int((frac[1:] + "000000000")[:9]) if frac else 0
    return True, secs, nanos


HAND = [
    # (class, input) ; verdicts come from rfc3339_check
    ("rfc-example", "1985-04-12T23:20:50.52Z"),
    ("rfc-example", "1996-12-19T16:39:57-08:00"),
    ("rfc-example", "1990-12-31T23:59:60Z"),
    ("rfc-example", "1990-12-31T15:59:60-08:00"),
    ("rfc-example", "1937-01-01T12:00:27.87+00:20"),
    ("lowercase", "2000-01-01t00:00:00z"),
    ("lowercase", "2000-01-01T00:00:00z"),
    ("lowercase", "2000-01-01t12:00:00+01:00"),
    ("offset", "2000-01-01T00:00:00-00:00"),
    ("offset", "2000-01-01T00:00:00+00:00"),
    ("offset", "2000-01-01T00:00:00+23:59"),
    ("offset", "2000-01-01T00:00:00-23:59"),
    ("offset", "2000-01-01T00:00:00+24:00"),
    ("offset", "2000-01-01T00:00:00+00:60"),
    ("offset", "2000-01-01T00:00:00+0000"),
    ("offset", "2000-01-01T00:00:00+00"),
    ("offset", "2000-01-01T00:00:00-0000"),
    ("offset", "2000-01-01T00:00:00+00:00:00"),
    ("offset", "2000-01-01T00:00:00"),
    ("offset", "2000-01-01T00:00:00UTC"),
    ("offset", "2000-01-01T00:00:00GMT"),
    ("offset", "2000-01-01T00:00:00 Z"),
    ("calendar", "2000-02-29T00:00:00Z"),
    ("calendar", "2400-02-29T00:00:00Z"),
    ("calendar", "1900-02-29T00:00:00Z"),
    ("calendar", "2100-02-29T00:00:00Z"),
    ("calendar", "2001-02-29T00:00:00Z"),
    ("calendar", "2000-02-30T00:00:00Z"),
    ("calendar", "2000-04-31T00:00:00Z"),
    ("calendar", "2000-06-31T00:00:00Z"),
    ("calendar", "2000-09-31T00:00:00Z"),
    ("calendar", "2000-11-31T00:00:00Z"),
    ("calendar", "2000-01-32T00:00:00Z"),
    ("calendar", "2000-00-01T00:00:00Z"),
    ("calendar", "2000-13-01T00:00:00Z"),
    ("calendar", "2000-01-00T00:00:00Z"),
    ("calendar", "0000-01-01T00:00:00Z"),
    ("calendar", "0000-02-29T00:00:00Z"),
    ("calendar", "9999-12-31T23:59:59.999999999Z"),
    ("time", "2000-01-01T24:00:00Z"),
    ("time", "2000-01-01T23:60:00Z"),
    ("time", "2000-01-01T23:59:61Z"),
    ("time", "2000-01-01T00:00Z"),
    ("time", "2000-01-01T0:00:00Z"),
    ("time", "2000-01-01T00:0:00Z"),
    ("time", "2000-01-01T00:00:0Z"),
    ("leap", "2016-12-31T23:59:60Z"),
    ("leap", "2016-12-31T23:59:60.5Z"),
    ("leap", "2017-01-01T08:59:60+09:00"),
    ("leap", "1972-06-30T23:59:60Z"),
    ("leap", "2021-12-31T23:59:60Z"),
    ("leap", "2026-12-31T23:59:60Z"),
    ("leap", "2000-01-01T12:00:60Z"),
    ("leap", "1990-12-31T23:59:60+01:00"),
    ("leap", "2016-12-31T22:59:60-01:00"),
    ("leap", "2016-12-31T23:58:60Z"),
    ("fraction", "2000-01-01T00:00:00.1Z"),
    ("fraction", "2000-01-01T00:00:00.123456789Z"),
    ("fraction", "2000-01-01T00:00:00.1234567891Z"),
    ("fraction", "2000-01-01T00:00:00.000000000000000000001Z"),
    ("fraction", "2000-01-01T00:00:00.Z"),
    ("fraction", "2000-01-01T00:00:00,5Z"),
    ("fraction", "2000-01-01T00:00:00.5.5Z"),
    ("fraction", "2000-01-01T00:00:00.-5Z"),
    ("fraction", "2000-01-01T00:00.5Z"),
    ("separator", "2000-01-01 00:00:00Z"),
    ("separator", "2000-01-01_00:00:00Z"),
    ("separator", "2000-01-01TT00:00:00Z"),
    ("separator", "2000-01-0100:00:00Z"),
    ("year", "10000-01-01T00:00:00Z"),
    ("year", "+2000-01-01T00:00:00Z"),
    ("year", "-0001-01-01T00:00:00Z"),
    ("year", "+002000-01-01T00:00:00Z"),
    ("year", "200-01-01T00:00:00Z"),
    ("iso-only", "20000101T000000Z"),
    ("iso-only", "2000-01-01T000000Z"),
    ("iso-only", "2000-001T00:00:00Z"),
    ("iso-only", "2000-W01-1T00:00:00Z"),
    ("iso-only", "2000-01-01"),
    ("iso-only", "2000-01-01T00:00:00.5+01"),
    ("iso-only", "2000-01-01T00:00:00+01:00[Europe/Paris]"),
    ("iso-only", "2000-01-01T00:00:00Z[UTC]"),
    ("digits", "2000-1-01T00:00:00Z"),
    ("digits", "2000-01-1T00:00:00Z"),
    ("digits", "２000-01-01T00:00:00Z"),
    ("digits", "2000-01-01T00:00:0５Z"),
    ("digits", "2000-01-01T00:00:00+0５:00"),
    ("digits", "2000-01-01T00:00:00.５Z"),
    ("trailing", "2000-01-01T00:00:00ZZ"),
    ("trailing", "2000-01-01T00:00:00Z "),
    ("trailing", " 2000-01-01T00:00:00Z"),
    ("trailing", "2000-01-01T00:00:00Z "),
    ("trailing", "2000-01-01T00:00:00+01:00Z"),
    ("trailing", ""),
]


def rfc3339_cases(rng):
    out = []
    for cls, s in HAND:
        out.append((cls, s))
    # random valid strings over the whole range
    for _ in range(3000):
        y = rng.randrange(0, 10000)
        mo = rng.randrange(1, 13)
        d = rng.randrange(1, dim(y, mo) + 1)
        h, mi, sec = rng.randrange(24), rng.randrange(60), rng.randrange(60)
        s = f"{y:04}-{mo:02}-{d:02}{rng.choice('Tt')}{h:02}:{mi:02}:{sec:02}"
        if rng.random() < 0.5:
            s += "." + "".join(rng.choice("0123456789") for _ in range(rng.randrange(1, 13)))
        r = rng.random()
        if r < 0.4:
            s += rng.choice("Zz")
        else:
            oh, om = rng.randrange(24), rng.randrange(60)
            s += f"{rng.choice('+-')}{oh:02}:{om:02}"
        out.append(("random", s))
    # single-byte mutations of valid strings
    alphabet = "0123456789-:.+TtZz _,0129"
    base = [s for c, s in out if c == "random"][:2000]
    for s in base:
        b = list(s)
        k = rng.randrange(4)
        i = rng.randrange(len(b))
        if k == 0:
            b[i] = rng.choice(alphabet)
        elif k == 1:
            del b[i]
        elif k == 2:
            b.insert(i, rng.choice(alphabet))
        else:  # field bump: set a 2-digit field to a boundary value
            j = rng.choice([5, 8, 11, 14, 17])
            b[j:j + 2] = list(rng.choice(["00", "12", "13", "23", "24", "29", "30", "31", "32", "59", "60", "61", "99"]))
        out.append(("mutation", "".join(b)))
    return out


DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
IMF = re.compile(r"(Mon|Tue|Wed|Thu|Fri|Sat|Sun), ([0-9]{2}) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) ([0-9]{4}) ([0-9]{2}):([0-9]{2}):([0-9]{2}) GMT\Z")


def imf_check(s):
    m = IMF.match(s)
    if not m:
        return False, None
    wd, d, mon, y, h, mi, sec = m.group(1), int(m.group(2)), MONTHS.index(m.group(3)) + 1, int(m.group(4)), int(m.group(5)), int(m.group(6)), int(m.group(7))
    if not (1 <= d <= dim(y, mon) and h <= 23 and mi <= 59 and sec <= 60):
        return False, None
    days = (dt.datetime(y if y > 0 else 400, mon, d) - EPOCH).days - (146097 if y == 0 else 0)
    if DAYS[(days + 3) % 7] != wd:
        return False, None
    if sec == 60 and not (h == 23 and mi == 59 and (y, mon, d) in LEAP_DAYS):
        return False, None
    return True, days * 86400 + h * 3600 + mi * 60 + sec


def imf_cases(rng):
    out = [
        ("rfc-example", "Sun, 06 Nov 1994 08:49:37 GMT"),
        ("obsolete", "Sunday, 06-Nov-94 08:49:37 GMT"),
        ("obsolete", "Sun Nov  6 08:49:37 1994"),
        ("case", "sun, 06 Nov 1994 08:49:37 GMT"),
        ("case", "Sun, 06 NOV 1994 08:49:37 GMT"),
        ("case", "Sun, 06 Nov 1994 08:49:37 gmt"),
        ("zone", "Sun, 06 Nov 1994 08:49:37 UTC"),
        ("zone", "Sun, 06 Nov 1994 08:49:37 +0000"),
        ("zone", "Sun, 06 Nov 1994 08:49:37"),
        ("weekday", "Mon, 06 Nov 1994 08:49:37 GMT"),
        ("calendar", "Tue, 29 Feb 2000 00:00:00 GMT"),
        ("calendar", "Thu, 29 Feb 1900 00:00:00 GMT"),
        ("calendar", "Thu, 31 Apr 2000 00:00:00 GMT"),
        ("time", "Sun, 06 Nov 1994 24:00:00 GMT"),
        ("leap", "Sat, 31 Dec 2016 23:59:60 GMT"),
        ("leap", "Fri, 31 Dec 2021 23:59:60 GMT"),
        ("digits", "Sun, 6 Nov 1994 08:49:37 GMT"),
        ("digits", "Sun, 06 Nov 94 08:49:37 GMT"),
        ("spacing", "Sun,  06 Nov 1994 08:49:37 GMT"),
        ("spacing", "Sun 06 Nov 1994 08:49:37 GMT"),
        ("trailing", "Sun, 06 Nov 1994 08:49:37 GMT "),
        ("range", "Sat, 01 Jan 0000 00:00:00 GMT"),
        ("range", "Fri, 31 Dec 9999 23:59:59 GMT"),
    ]
    rand = []
    for _ in range(2000):
        secs = rng.randrange(-62167219200, 253402300800)
        days, sod = divmod(secs, 86400)
        if days < -719162:  # before 0001-01-01: Python has no year 0, shift by one 400-year cycle
            d = EPOCH + dt.timedelta(days=days + 146097)
            y = d.year - 400
        else:
            d = EPOCH + dt.timedelta(days=days)
            y = d.year
        s = f"{DAYS[(days + 3) % 7]}, {d.day:02} {MONTHS[d.month - 1]} {y:04} {sod // 3600:02}:{sod // 60 % 60:02}:{sod % 60:02} GMT"
        rand.append(("random", s))
    out += rand
    alphabet = "0123456789 :,GMTSunMonDec"
    for _, s in rand[:1500]:
        b = list(s)
        i = rng.randrange(len(b))
        k = rng.randrange(3)
        if k == 0:
            b[i] = rng.choice(alphabet)
        elif k == 1:
            del b[i]
        else:
            b.insert(i, rng.choice(alphabet))
        out.append(("mutation", "".join(b)))
    return out


def main(out_dir):
    rng = random.Random(20261209)
    with open(f"{out_dir}/rfc3339_corpus.tsv", "w", encoding="utf-8") as f:
        f.write("# verdict\tclass\tinput\tunix_secs\tnanos  (generated by research/fastdate/make_corpus.py)\n")
        n = {True: 0, False: 0}
        for cls, s in rfc3339_cases(rng):
            ok, secs, nanos = rfc3339_check(s)
            n[ok] += 1
            f.write(f"{'valid' if ok else 'invalid'}\t{cls}\t{s}\t{secs if ok else ''}\t{nanos if ok else ''}\n")
    print(f"rfc3339_corpus.tsv: {n[True]} valid, {n[False]} invalid")
    with open(f"{out_dir}/httpdate_corpus.tsv", "w", encoding="utf-8") as f:
        f.write("# verdict\tclass\tinput\tunix_secs  (IMF-fixdate only; generated by research/fastdate/make_corpus.py)\n")
        n = {True: 0, False: 0}
        for cls, s in imf_cases(rng):
            ok, secs = imf_check(s)
            n[ok] += 1
            f.write(f"{'valid' if ok else 'invalid'}\t{cls}\t{s}\t{secs if ok else ''}\n")
    print(f"httpdate_corpus.tsv: {n[True]} valid, {n[False]} invalid")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else ".")
