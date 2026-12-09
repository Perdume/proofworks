#!/usr/bin/env python3
"""Write the datefmt oracle inputs (deterministic; run with python3 -I).

    python3 -I research/datefmt/gen_cases.py [--check]

--check compares instead of writing (the sweep contexts follow DST
transitions of the system tz database, so a tzdata change shows up here).

crates/datefmt/tests/data/
  contexts.tsv          id, epoch seconds, nanoseconds, IANA zone, locale
  patterns-ldml.txt     one LDML-family pattern per line (escaped, see esc())
  patterns-strftime.txt one strftime-family pattern per line

Every oracle probe formats every pattern of its family at every context and
prints one line per pattern: the escaped outputs joined by tabs, "!ERR <kind>"
where the library rejects the pattern.
"""
import random
import sys
from datetime import datetime, timezone

HERE = __file__.rsplit("/", 1)[0] if "/" in __file__ else "."
DATA = HERE + "/../../crates/datefmt/tests/data"


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


# (instant, nanoseconds, zone, locale). The instants sit where formats disagree:
# week-based years at year ends, midnight and noon for the hour cycles, DST
# gaps and folds, half-hour offsets, fractions with every digit set.
CONTEXTS = [
    ("2025-12-29T13:05:09", 123456789, "UTC", "en-US"),  # Mon; ISO 2026-W01, US week-year 2026
    ("2025-12-29T13:05:09", 123456789, "Asia/Seoul", "en-GB"),
    ("2025-12-29T13:05:09", 123456789, "America/New_York", "en"),
    ("2024-12-29T15:00:00", 0, "America/New_York", "en-US"),  # Sun; US week-year 2025, ISO 2024-W52
    ("2024-12-29T15:00:00", 0, "Europe/London", "en-GB"),
    ("2024-12-29T15:00:00", 0, "UTC", "en"),
    ("2021-01-01T23:59:59", 999000000, "UTC", "en-GB"),  # Fri; ISO 2020-W53
    ("2021-01-01T23:59:59", 999000000, "Asia/Kolkata", "en-US"),
    ("2024-02-29T12:00:00", 0, "Europe/London", "en-GB"),  # leap day noon
    ("2023-01-01T00:00:00", 0, "UTC", "en-US"),  # Sunday midnight
    ("2023-01-01T00:00:00", 0, "America/St_Johns", "en"),  # -03:30
    ("2026-03-08T06:59:59", 0, "America/New_York", "en-US"),  # 01:59:59 EST
    ("2026-03-08T07:00:00", 0, "America/New_York", "en-US"),  # 03:00 EDT
    ("2026-11-01T05:30:00", 0, "America/New_York", "en-GB"),  # 01:30 EDT (fold)
    ("2026-11-01T06:30:00", 0, "America/New_York", "en"),  # 01:30 EST (fold)
    ("2025-06-15T20:45:30", 500000000, "Asia/Seoul", "en-US"),
    ("2000-01-01T00:00:00", 0, "UTC", "en-GB"),
    ("1999-12-31T23:59:59", 1, "UTC", "en"),
    ("1970-01-01T00:00:00", 0, "UTC", "en-US"),
    ("2027-01-01T12:30:00", 0, "Europe/London", "en"),  # Fri; ISO 2026-W53
    ("2010-01-03T18:00:00", 0, "UTC", "en-GB"),  # Sun; ISO 2009-W53
    ("9999-12-31T23:59:59", 999999999, "UTC", "en-US"),
    ("1600-02-29T09:08:07", 6000000, "UTC", "en"),
    ("2008-12-29T00:00:00", 0, "UTC", "en"),  # Mon; ISO 2009-W01
    ("2025-08-31T10:11:12", 10000000, "Europe/London", "en-GB"),  # Sun, 6th US week of month
    ("2025-09-07T16:00:00", 250000000, "Europe/London", "en-GB"),  # en-GB abbreviates September "Sept"
    ("2025-09-07T16:00:00", 250000000, "America/Los_Angeles", "en-US"),
    ("2026-07-04T19:30:45", 42000000, "Australia/Sydney", "en"),  # southern winter, AEST
]

LETTERS = [chr(c) for c in range(ord("A"), ord("Z") + 1)] + [chr(c) for c in range(ord("a"), ord("z") + 1)]
WIDE = set("yuYSnNADgeQqrUlFdhHkKmsw")

LDML_COMMON = [
    "yyyy-MM-dd", "YYYY-MM-dd", "yyyy-MM-DD", "YYYY-MM-DD", "uuuu-MM-dd", "yyyy-mm-dd", "dd/MM/yyyy", "MM/dd/yyyy",
    "MM/dd/yy", "dd.MM.yyyy", "yyyyMMdd", "yyyyMMddHHmmss", "yyyy-MM-dd HH:mm:ss", "yyyy-MM-dd hh:mm:ss",
    "yyyy-MM-dd hh:mm:ss a", "yyyy-MM-dd kk:mm:ss", "yyyy-MM-dd KK:mm a", "yyyy-MM-dd HH:MM:ss",
    "yyyy-MM-dd'T'HH:mm:ss", "yyyy-MM-dd'T'HH:mm:ss'Z'", "yyyy-MM-dd'T'HH:mm:ssZ", "yyyy-MM-dd'T'HH:mm:ssXXX",
    "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", "yyyy-MM-dd'T'HH:mm:ss.SSSZ", "yyyy-MM-dd'T'HH:mm:ss.SSSSSSXXX",
    "yyyy-MM-dd'T'HH:mm:ss.SSSSSSSSSxxx", "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "yyyy-MM-dd'T'HH:mm:ssxxx",
    "yyyy-MM-dd HH:mm:ss.S", "yyyy-MM-dd HH:mm:ss.SS", "HH:mm:ss.SSSSSS", "HH:mm:ss,SSS",
    "EEE, dd MMM yyyy HH:mm:ss zzz", "EEE, dd MMM yyyy HH:mm:ss Z", "EEEE, MMMM d, yyyy", "MMM d, yyyy h:mm a",
    "MMMM d, y", "d MMMM yyyy", "EEEE", "EEE", "MMM", "MMMM", "MMMMM", "LLLL", "cccc", "eeee", "QQQ yyyy",
    "'Q'Q yyyy", "YYYY-'W'ww-e", "YYYY-'W'ww-u", "YYYY-'W'ww", "'week' w 'of' YYYY", "w", "ww", "W", "D", "DDD",
    "h 'o''clock' a", "'It''s' h:mm a", "''", "''''", "'yyyy'", "yyyy'", "'", "''yyyy''", "yyyy 'at' HH:mm",
    "z", "zzzz", "Z", "ZZZZ", "ZZZZZ", "X", "XX", "XXX", "x", "xx", "xxx", "O", "OOOO", "VV", "v", "vvvv",
    "yyyy-MM-dd'T'HH:mm:ss.SSSZZZZZ", "[yyyy-MM-dd]", "yyyy[-MM[-dd]]", "yyyy-MM-dd[ HH:mm]", "[", "]",
    "{yyyy}", "#", "yyyy#MM", "yyyy年MM月dd日", "yyyy.MM.dd G 'at' HH:mm:ss z", "hh 'o''clock' a, zzzz",
    "K:mm a, z", "yyyyy.MMMMM.dd GGG hh:mm aaa", "EEE, d MMM yyyy HH:mm:ss Z", "yyMMddHHmmssZ",
    "yyyy-MM-dd'T'HH:mm:ss.SSSZ", "YYYY-MM-dd'T'HH:mm:ss", "dd MMM yyyy", "dd-MMM-yy", "MMM dd, yyyy",
    "E MMM dd HH:mm:ss z yyyy", "yyyy-MM-dd HH:mm:ss.SSS", "yyyy-MM-dd HH:mm:ss.SSSSSS", "HH:mm", "hh:mm",
    "h:mm a", "H:mm", "k:mm", "K:mm", "mm:ss", "MM:ss", "a", "aa", "aaa", "aaaa", "aaaaa", "B", "BBBB", "b",
    "yyyy-MM-dd'T'HH:mm:ss.nnnnnnnnn", "N", "A", "n", "g", "Q", "q", "QQQQ", "qqqq", "u", "uu", "uuuu", "e", "ee",
    "eee", "c", "ccc", "F", "E", "EEEEE", "EEEEEE", "G", "GGGG", "GGGGG", "y", "yy", "yyy", "Y", "YY", "YYY",
    "yyyy-MM-dd'T'HH:mm:ss.SSSSSSSSSZ", "yyyy-MM-dd'T'HH:mm:ss.SSSSSSSSSS", "dd/MM/yyyy HH:mm", "M/d/yy",
    "M/d/yyyy h:mm:ss a", "yyyy/M/d", "d/M/yyyy", "MMMM yyyy", "MMM yyyy", "yyyy-'Q'Q", "yyyy-'W'ww",
    "yyyy-DDD", "uuuu-DDD", "YYYY-DDD", "EEE MMM d HH:mm:ss yyyy", "HH:mm:ss zzzz", "HH:mm:ss VV",
    "HH:mm:ss O", "HH:mm:ss X", "yyyy-MM-dd'T'HH:mm:ss.SSSX", "yyyy-MM-dd'T'HH:mm:ssXX", "MM-dd-yyyy",
    "dd/MM/YYYY", "dd/MM/yy", "yyyy-MM-dd'T'HH:mm", "yyyy-MM-dd-HH-mm-ss", "yyyyMMdd'T'HHmmss'Z'",
    "yyyyMMddHHmmssSSS", "yyyy_MM_dd", "HHmmss", "Hmm", "hmm a", "Ka", "ha", "h a", "H", "HH", "hh", "kk", "KK",
    "mm", "ss", "SSS", "SS", "S", "MM", "dd", "DD", "M", "d", "L", "LL", "LLL", "LLLLL", "MMMMMM", "dddd", "do",
    "Do", "yo", "Mo", "wo", "Qo", "eo", "R", "RR", "RRRR", "I", "II", "i", "ii", "iii", "iiii", "t", "T", "P",
    "PP", "PPP", "PPPP", "p", "pp", "ppp", "pppp", "Pp", "PPpp", "PPPppp", "PPPPpppp", "dd 'de' MMMM",
    "'' 'a''b' ''", "'unterminated", "it is yyyy", "yyyy !@$%^&*()-_=+;:,.<>/?|~`", "yyyy\u00e9MM", "MM\u00b7dd",
    "yyyy-MM-dd\u0301", "yyyy\U0001F600MM", "\u0661", "yyyy\tMM",
]


def ldml_patterns():
    out = []
    for c in LETTERS:
        top = 10 if c in WIDE else 6
        for w in range(1, top + 1):
            out.append(c * w)
    out += LDML_COMMON
    # Random two-to-five token compositions from tokens most LDML dialects accept.
    rng = random.Random(20261209)
    toks = ["yyyy", "yy", "y", "YYYY", "uuuu", "MM", "M", "MMM", "MMMM", "LLL", "dd", "d", "DD", "D", "DDD", "EEE",
            "EEEE", "e", "c", "ww", "w", "W", "HH", "H", "hh", "h", "kk", "KK", "a", "mm", "m", "ss", "s", "SSS", "S",
            "SSSSSS", "Z", "ZZZZZ", "XXX", "X", "xx", "z", "zzzz", "G", "Q", "QQQ", "'T'", "'at'", "''"]
    seps = ["-", "/", ":", " ", ".", "", ", ", "T"]
    seen = set(out)
    n = 0
    while n < 160:
        k = rng.randint(2, 5)
        p = ""
        for i in range(k):
            if i:
                p += rng.choice(seps)
            p += rng.choice(toks)
        # "T" next to a letter run is a letter, keep only well-formed separators
        if p not in seen:
            seen.add(p)
            out.append(p)
            n += 1
    return dedup(out)


STRF_COMMON = [
    "%Y-%m-%d", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%dT%H:%M:%S.%f%z", "%Y-%m-%d %H:%M:%S.%f",
    "%Y-%m-%dT%H:%M:%S.%3N%:z", "%Y-%m-%dT%H:%M:%S.%L%z", "%G-W%V-%u", "%Y-W%V-%u", "%G-W%V", "%Y-%U", "%Y-%W",
    "%d/%m/%Y", "%m/%d/%y", "%D", "%F", "%T", "%R", "%r", "%c", "%x", "%X", "%a, %d %b %Y %H:%M:%S %z",
    "%a, %d %b %Y %H:%M:%S %Z", "%A %B %-d %Y", "%-m/%-d/%Y", "%e-%b-%Y", "%I:%M %p", "%l:%M %P", "%k:%M",
    "%H%M%S", "%Y%m%d%H%M%S", "%s", "%s.%N", "%s%L", "%Q", "%j", "%-j", "%C", "%y", "%g", "%u", "%w", "%U %W %V",
    "%h", "%n", "%t", "%%", "%%Y", "%", "100%", "%Y%", "%q", "%J", "%i", "%K", "%E", "%O", "%EY", "%Ey", "%EC",
    "%Ex", "%EX", "%Ec", "%Od", "%Oe", "%OH", "%OI", "%Om", "%OM", "%OS", "%Ou", "%OU", "%OV", "%Ow", "%OW", "%Oy",
    "%:z", "%::z", "%:::z", "%::::z", "%-z", "%_z", "%0z", "%10z", "%-:z", "%_10:z", "%^a", "%^A", "%^b", "%^B",
    "%^p", "%#p", "%#P", "%#a", "%#A", "%#b", "%#B", "%#Z", "%^Z", "%-H", "%_H", "%0e", "%-e", "%_m", "%10Y",
    "%-10Y", "%_10Y", "%010Y", "%^10B", "%-^B", "%3N", "%6N", "%9N", "%12N", "%N", "%-N", "%_N", "%03L", "%L",
    "%1N", "%0N", "%v", "%+", "%Ez", "%Oz", "%P", "%f", "%3f", "%-f", "%F %T", "%Y-%m-%d %H:%M:%S %Z",
    "[%d/%b/%Y:%H:%M:%S %z]", "%Y-%m-%d_%H-%M-%S", "%Y%m%dT%H%M%SZ", "%Y年%m月%d日", "%Y\u00e9%m", "\u00e9",
    "%\u00e9", "%Y\U0001F600", "%Y\t%m", "%5%", "%-%", "%_", "%-", "%^", "%#", "%0", "%1", "%:", "%::",
    "%Ec %EC %Ex %EX %Ey %EY", "%Lx", "%lY", "%hY", "%5d", "%5j", "%5s", "%30a", "%-I", "%_I", "%-l", "%-k",
    "%_k", "%0k", "%0l", "%-p", "%_p", "%10p", "%G", "%-G", "%_G", "%-V", "%-U", "%-W", "%-y", "%-C", "%-g",
    "%-u", "%-w", "%-M", "%-S", "%-s", "%-d", "%-m", "%_d", "%_y", "%_j", "%_S", "%_M", "%0d", "%0j", "%10d",
    "%10s", "%-10s", "%3S", "%3H", "%1Y", "%2Y", "%3Y", "%4Y", "%5Y", "%1y", "%3y", "%1C", "%3C", "%1m",
]


def strftime_patterns():
    out = []
    for c in LETTERS:
        out.append("%" + c)
        for f in "-_0^#":
            out.append("%" + f + c)
        out.append("%3" + c)
    out += STRF_COMMON
    return dedup(out)


def dedup(xs):
    seen, out = set(), []
    for x in xs:
        if x not in seen:
            seen.add(x)
            out.append(x)
    return out


# The sweep: few patterns, many instants. Year ends (week-based years, %U/%W,
# day of year) across the whole supported range in UTC, every DST transition
# of 2024-2030 in zones whose rules have been stable since 2011, and random
# instants of 2024-2037 in every built-in zone.
SWEEP_LDML = [
    "yyyy-MM-dd'T'HH:mm:ss.SSS", "YYYY-'W'ww-e", "Y w W e c", "YY", "uuuu-DDD", "D F", "EEE EEEE EEEEE",
    "MMM MMMM MMMMM LLL", "a h hh K k H", "z", "zzzz", "v", "vvvv", "O OOOO", "XXX X x xx", "Z ZZZZZ", "VV",
    "B", "b", "QQQ QQQQ q", "g", "A",
]
SWEEP_STRFTIME = [
    "%G-W%V-%u %g", "%Y %U %W %w %j", "%Y-%m-%d %H:%M:%S %z %Z", "%a %A %b %B %p %P", "%I %l %k %e",
    "%s", "%C %y %D %F %T %r %R", "%c", "%:z %-d %-m %-H %_d %_H", "%N %L %f",
]
SWEEP_YEARS = [1583, 1584, 1600, 1601, 1700, 1752, 1800, 1899, 1900, 1904, 1969, 1970] + list(range(1996, 2036)) + [
    2096, 2100, 2400, 2800, 3000, 5000, 9998, 9999]
DST_ZONES = ["America/New_York", "America/Los_Angeles", "America/St_Johns", "Europe/London", "Europe/Dublin",
             "Europe/Paris", "Australia/Sydney", "Australia/Lord_Howe", "Pacific/Auckland", "Pacific/Chatham"]
LOCALES = ["en", "en-US", "en-GB"]
MAX_SECS = 253402300799  # 9999-12-31T23:59:59Z


def sweep_contexts():
    from zoneinfo import ZoneInfo
    out = []
    i = 0
    for y in SWEEP_YEARS:
        for d in range(-7, 8):
            base = datetime(y, 12, 31, tzinfo=timezone.utc).timestamp() + d * 86400
            if base + 86400 > MAX_SECS:
                continue
            i += 1
            sec = int(base) + (i * 7 % 24) * 3600 + (i * 13 % 60) * 60 + (i * 29 % 60)
            out.append((sec, (i * 987654321) % 1000000000, "UTC", LOCALES[i % 3]))
    for z in DST_ZONES:
        tz = ZoneInfo(z)
        t = int(datetime(2024, 1, 1, tzinfo=timezone.utc).timestamp())
        end = int(datetime(2031, 1, 1, tzinfo=timezone.utc).timestamp())
        off = lambda s: datetime.fromtimestamp(s, tz).utcoffset()
        while t < end:
            n = t + 6 * 3600
            if off(n) != off(t):
                lo, hi = t, n
                while hi - lo > 1:
                    mid = (lo + hi) // 2
                    if off(mid) == off(t):
                        lo = mid
                    else:
                        hi = mid
                for s in (hi - 1, hi, hi + 1800):
                    i += 1
                    out.append((s, (i * 123456789) % 1000000000, z, LOCALES[i % 3]))
            t = n
    zones = [l.strip() for l in open(f"{DATA}/zones.txt", encoding="utf-8") if l.strip()]
    rng = random.Random(20261210)
    lo = int(datetime(2024, 1, 1, tzinfo=timezone.utc).timestamp())
    hi = int(datetime(2038, 1, 1, tzinfo=timezone.utc).timestamp())
    for _ in range(240):
        out.append((rng.randrange(lo, hi), rng.randrange(1000000000), rng.choice(zones), rng.choice(LOCALES)))
    return out


def files():
    out = {}
    lines = []
    for i, (iso, ns, zone, loc) in enumerate(CONTEXTS, 1):
        sec = int(datetime.fromisoformat(iso).replace(tzinfo=timezone.utc).timestamp())
        lines.append(f"c{i:02d}\t{sec}\t{ns}\t{zone}\t{loc}\n")
    out["contexts.tsv"] = "".join(lines)
    out["sweep-contexts.tsv"] = "".join(
        f"s{i:04d}\t{sec}\t{ns}\t{zone}\t{loc}\n" for i, (sec, ns, zone, loc) in enumerate(sweep_contexts(), 1))
    for name, pats in (("ldml", ldml_patterns()), ("strftime", strftime_patterns()), ("sweep-ldml", SWEEP_LDML),
                       ("sweep-strftime", SWEEP_STRFTIME)):
        out[f"patterns-{name}.txt"] = "".join(esc(p) + "\n" for p in pats)
    return out


def main():
    check = "--check" in sys.argv
    stale = []
    for name, text in files().items():
        path = f"{DATA}/{name}"
        if check:
            with open(path, encoding="utf-8") as f:
                if f.read() != text:
                    stale.append(name)
        else:
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
    if stale:
        sys.exit(f"gen_cases: differs from the committed case lists: {' '.join(stale)}")
    print("gen_cases: case lists " + ("up to date" if check else "written"))


if __name__ == "__main__":
    main()
