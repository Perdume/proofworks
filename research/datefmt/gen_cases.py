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


# ---------------------------------------------------------------- D1b dialects
# moment, dayjs, Go layouts, PHP date(), PostgreSQL to_char, MySQL DATE_FORMAT
# and .NET custom/standard formats run over contexts-ext.tsv: the 28 contexts
# above plus instants whose zone comes from the system tz database (sixth
# column "tzif"): local mean time offsets with seconds (New York -4:56:02,
# Madras +5:21:10, Tokyo +9:18:59), where the libraries round, truncate or
# keep the seconds differently, and a few modern edges. (Zones whose history
# lives in tzdata's backzone file, such as Amsterdam, are avoided: Node's ICU
# and the system tz database disagree there before 1970.)
EXT_CONTEXTS = [
    ("1600-02-29T09:08:07", 6000000, "America/New_York", "en"),
    ("1900-06-15T12:34:56", 789000000, "Asia/Kolkata", "en-GB"),
    ("1900-01-01T00:00:00", 0, "Europe/Dublin", "en-GB"),
    ("1880-01-01T00:00:00", 500000000, "Asia/Tokyo", "en-US"),
    ("1900-01-01T12:00:00", 0, "America/Sao_Paulo", "en"),
    ("1900-01-01T00:00:00", 0, "Asia/Shanghai", "en"),
    ("1839-12-31T12:00:00", 0, "Europe/London", "en-GB"),
    ("1900-01-01T00:00:00", 0, "Asia/Kathmandu", "en"),
    ("1969-12-31T23:59:59", 999000000, "UTC", "en"),
    ("1969-12-31T23:59:59", 500000000, "America/St_Johns", "en-US"),
    ("2025-07-15T10:00:00", 0, "Europe/Dublin", "en-GB"),
    ("2025-11-15T10:00:00", 0, "Europe/Dublin", "en"),
    ("2026-01-15T03:04:05", 6000, "Asia/Kathmandu", "en"),
    ("2025-06-01T12:00:00", 0, "Pacific/Chatham", "en-US"),
    ("2025-10-05T15:30:00", 0, "Australia/Lord_Howe", "en-GB"),
    ("2025-12-31T23:30:00", 0, "Pacific/Auckland", "en"),
]

# Patterns that appear in code written for some other library: every
# letter-pattern dialect renders them, so `datefmt compare` output is pinned
# by the oracles for the classic cross-library mix-ups.
CROSS_LETTERS = [
    "YYYY-MM-DD", "YYYY-MM-DD HH:mm:ss", "YYYY-MM-DDTHH:mm:ssZ", "YYYY-MM-DDTHH:mm:ss.SSSZ", "DD/MM/YYYY",
    "MM/DD/YYYY", "YYYYMMDD", "YYYY-MM-DD hh:mm A", "dddd, MMMM Do YYYY", "ddd MMM D YYYY", "HH:mm:ss.SSS",
    "2006-01-02", "2006-01-02 15:04:05", "2006-01-02T15:04:05Z07:00", "Jan 2, 2006 at 3:04pm (MST)",
    "Y-m-d", "Y-m-d H:i:s", "D, d M Y H:i:s O", "jS F Y", "YYYY-MM-DD HH24:MI:SS", "YYYY-MM-DD HH:MI:SS AM",
    "DD-MON-YYYY", "FMMonth DD, YYYY", "yyyy-MM-ddTHH:mm:ss.fffK", "dd/MM/yyyy HH:mm:ss", "M/d/yyyy h:mm:ss tt",
    "yyyy-mm-dd", "yyyy-mm-dd hh24:mi:ss", "Day Month", "Quarter Q", "The day is d", "at", "now",
]

MOMENT_COMMON = [
    "YYYY-MM-DD", "YYYY-MM-DDTHH:mm:ssZ", "YYYY-MM-DDTHH:mm:ss.SSSZ", "YYYY-MM-DDTHH:mm:ss.SSS[Z]",
    "YYYY-MM-DD HH:mm:ss", "MMMM Do YYYY, h:mm:ss a", "dddd", "MMM Do YY", "YYYY [escaped] YYYY", "x", "X",
    "gggg-[W]ww-e", "GGGG-[W]WW-E", "GGGG-[W]WW", "YYYY-[W]WW", "YYYY-[W]ww", "ddd, DD MMM YYYY HH:mm:ss ZZ",
    "DD/MM/YYYY", "MM/DD/YYYY", "YYYYMMDD", "HH:mm:ss.SSS", "h:mm A", "kk:mm", "YYYY-[Q]Q", "DDDD", "DDD",
    "YYYYYY-MM-DD", "Y-MM-DD", "N y", "NNNN yo", "yyyy-MM-dd", "YYYY-MM-dd", "dd/MM/yyyy", "yyyy-MM-dd HH:mm:ss",
    "hh:mm:ss a", "HH:mm:ss Z", "LT", "LTS", "L", "LL", "LLL", "LLLL", "l", "ll", "lll", "llll", "LLLLL", "ML",
    "LLL[L]", "[L]", "\\L", "\\\\L", "\\YYYY", "\\\\YYYY", "\\[YYYY]", "[YYYY", "YYYY]", "[]", "[a]", "[a[b]c]",
    "[a] YYYY] [b]", "[[YYYY]]", "]", "[", "\\", "a\\", "\\\\", "YYYY\nMM", "[YYYY\nMM]", "YYYY\rMM", "YYYY\tMM",
    "w|", "W|", "w|w", "Hmm", "Hmmss", "hmm", "hmmss", "Hmmssa", "eHHmm", "\\eHHmm", "eHH", "\\e", "e", "E",
    "Mo", "Do", "DDDo", "do", "wo", "Wo", "Qo", "yo", "ko", "Ho", "Yo", "Eo", "eo", "Go", "go", "So",
    "DDDDD", "YYYYYYY", "MMMMM", "ddddd", "NNNNNN", "yyyyy", "SSSSSSSSSS", "ZZZ", "zzz", "z", "zz",
    "A a", "hh A", "H:mm", "YYYY-MM-DD[T]HH:mm:ss", "YYYY-MM-DDTHH:mm:ss[Z]", "[Today is] dddd",
    "[It's] YYYY", "YYYY年MM月DD日", "YYYYéMM", "YYYY\U0001F600MM", "١", "__proto__", "constructor",
    "toString", "valueOf", "hasOwnProperty", "Q[Q]Q", "SSS SS S", "x.SSS", "X.SSS", "Y", "YY", "YYY",
    "y yy yyy yyyy", "gg GG", "ggggg GGGGG",
]

GO_COMMON = [
    "2006-01-02", "2006-01-02T15:04:05Z07:00", "2006-01-02T15:04:05.999999999Z07:00", "Mon Jan _2 15:04:05 2006",
    "Mon Jan _2 15:04:05 MST 2006", "Mon Jan 02 15:04:05 -0700 2006", "02 Jan 06 15:04 MST", "02 Jan 06 15:04 -0700",
    "Monday, 02-Jan-06 15:04:05 MST", "Mon, 02 Jan 2006 15:04:05 MST", "Mon, 02 Jan 2006 15:04:05 -0700", "3:04PM",
    "Jan _2 15:04:05", "Jan _2 15:04:05.000", "Jan _2 15:04:05.000000", "Jan _2 15:04:05.000000000",
    "2006-01-02 15:04:05", "15:04:05", "2006-02-01", "2006-01-02 03:04:05", "2006-01-02T15:04:05Z",
    "15:04:05.999", "15:04:05,000", "15:04:05,999", "15:04:05.9", "15:04:05.0", "15:04:05.0000000000",
    "15:04:05.99999999999", "05.0001", "05.0009", "05.990", ".000", ".999", ".", ",", "..000", "Monthly",
    "Month", "January", "Janu", "Jan.", "Jan", "Janx", "JanX", "MonTue", "Mon", "Mond", "Monday", "MST",
    "MSTX", "MSt", "-07", "-0700", "-07:00", "-070000", "-07:00:00", "Z07", "Z0700", "Z07:00", "Z070000",
    "Z07:00:00", "-7", "Z7", "Z", "-", "_2006", "__2", "___2", "_2", "_", "002", "0002", "00", "01", "02", "03",
    "04", "05", "06", "07", "08", "09", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "15",
    "16", "20", "200", "2006", "20066", "06", "PM", "pm", "Pm", "pM", "PMX", "v1.2", "Q1 2006", "2006 Q1",
    "Version 1", "Day 2", "1st", "10:04", "2006-01-02 15:04:05.000 -0700 MST", "2006-01-02T15:04:05.000000Z07:00",
    "20060102150405", "060102", "Jan 2, 2006 at 3:04pm (MST)", "January 2, 2006", "Monday, January 2, 2006",
    "2006年01月02日", "2006é05", "2006\U0001F60001", "١", "2006-01-02\n15:04", "YYYY-MM-DD",
    "yyyy-MM-dd", "yyyy-MM-dd HH:mm:ss", "%Y-%m-%d", "2006-1-2 3:4:5", "15h04", "002/2006", "__2/2006",
    "Mon Jan 2", "MonJan2", "JanMon", "2006-01-02T15:04:05.999Z", "2006-01-02T15:04:05.000Z", "3:04:05 pm",
    "03:04 PM", "15:04 MST", "15:04 -07", "Z07:00 -07:00 Z0700 -0700",
]

PHP_COMMON = [
    "Y-m-d", "Y-m-d H:i:s", "D, d M Y H:i:s O", "c", "r", "U", "Y-m-d\\TH:i:sP", "Y-m-dTH:i:sP",
    "Y-m-d\\TH:i:s\\Z", "Y-m-dTH:i:sZ", "jS F Y", "l jS \\of F Y h:i:s A", "l jS of F Y h:i:s A",
    "D M j G:i:s T Y", "H:m:s \\m \\i\\s \\m\\o\\n\\t\\h", "Y-m-d H:i:s.u", "Y-m-d H:i:s.v", "o-\\WW-N",
    "Y-\\WW-N", "o-W", "Y \\a\\t g:i a", "Y at g:i a", "d/m/Y", "m/d/Y", "Ymd", "YmdHis", "H:i", "h:i A",
    "g:i a", "G:i", "y", "Y-m-d H:i:s T", "Y-m-d H:i:s e", "Y-m-d H:i:s O", "Y-m-d H:i:s P", "Y-m-d H:i:s p",
    "DATE_ATOM", "Y-m-d\\TH:i:sP", "D, d M Y H:i:s \\G\\M\\T", "l, d-M-Y H:i:s T", "D, d M y H:i:s O",
    "Y-m-d\\TH:i:s.vP", "Y-m-d\\TH:i:s.uP", "\\Y", "\\\\Y", "Y\\", "\\", "\\\\", "Y\\\\", "\\\\\\Y",
    "Y-m-d H:i:s \\U\\T\\C", "z", "t", "L", "B", "I", "e", "T", "Z", "p", "P", "O", "X", "x", "u", "v", "S",
    "N", "w", "W", "o", "jS", "dS", "zS", "nS", "Y年m月d日", "Yém", "Y\U0001F600m", "١",
    "Y-m-d\nH:i", "Y\tm", "YYYY-MM-DD", "yyyy-MM-dd", "%Y-%m-%d", "Y-M-D", "today", "Today is l",
]

PG_KEYWORDS = [
    "A.D.", "A.M.", "AD", "AM", "B.C.", "BC", "CC", "DAY", "DDD", "DD", "DY", "Day", "Dy", "D", "FF1", "FF2",
    "FF3", "FF4", "FF5", "FF6", "FX", "HH24", "HH12", "HH", "IDDD", "ID", "IW", "IYYY", "IYY", "IY", "I", "J",
    "MI", "MM", "MONTH", "MON", "MS", "Month", "Mon", "OF", "P.M.", "PM", "Q", "RM", "SSSSS", "SSSS", "SS",
    "TZH", "TZM", "TZ", "US", "WW", "W", "Y,YYY", "YYYY", "YYY", "YY", "Y",
    "a.d.", "a.m.", "ad", "am", "b.c.", "bc", "cc", "day", "ddd", "dd", "dy", "d", "ff1", "ff2", "ff3", "ff4",
    "ff5", "ff6", "fx", "hh24", "hh12", "hh", "iddd", "id", "iw", "iyyy", "iyy", "iy", "i", "j", "mi", "mm",
    "month", "mon", "ms", "of", "p.m.", "pm", "q", "rm", "sssss", "ssss", "ss", "tzh", "tzm", "tz", "us", "ww",
    "w", "y,yyy", "yyyy", "yyy", "yy", "y",
]

PG_COMMON = [
    "YYYY-MM-DD", "YYYY-MM-DD HH24:MI:SS", "YYYY-MM-DD HH:MI:SS", "YYYY-MM-DD HH:MM:SS", "YYYY-MM-DD HH12:MI:SS AM",
    "YYYY-MM-DD\"T\"HH24:MI:SS.MSOF", "YYYY-MM-DD\"T\"HH24:MI:SS.USTZH:TZM", "YYYY-MM-DDTHH24:MI:SS",
    "Day, DD Month YYYY", "FMDay, FMDD FMMonth YYYY", "Dy Mon DD HH24:MI:SS YYYY TZ", "IYYY-\"W\"IW-ID",
    "YYYY-\"W\"IW", "YYYY-WW", "\"quoted\"", "\"unterminated", "\\\"", "\"a\\\"b\"", "\"a\\b\"", "\"\\\\\"",
    "\\\\", "\\", "a\\", "\"\"", "Quarter Q", "Month Day", "day dd", "Hh", "Mm", "Dd", "FMTMDay", "TMMonth",
    "TMMON", "TMmon", "TMDay", "TMDY", "TMdy", "TMday", "FM", "FMx", "TH", "x TH", "DDTHth", "FMFMDD", "TMFMMonth",
    "FMTMMonth", "DDSP", "DDTHSP", "DDSPTH", "FXYYYY", "FX YYYY", "fxYYYY", "YYYY-MM-DDFX", "MonthTH", "OFTH",
    "TZTH", "HH24TH:MITH:SSTH", "FMHH24:FMMI", "FMSSSS", "FMMS FMUS FMFF3", "MSTH", "USth", "FF3TH", "FMOF",
    "FMTZH:TZM", "FMCC", "CCth", "FMYYYY", "FMYYY", "FMYY", "FMY", "FMIYYY", "FMIYY", "FMIY", "FMI", "FMWW",
    "FMIW", "FMDDD", "FMIDDD", "FMRM", "FMrm", "RMth", "FMMONTH", "FMmonth", "FMDAY", "FMday", "FMMon", "MONTHMONTH",
    "YYYYMMDD", "YYYYMMDDHH24MISS", "HH24MI", "Y,YYYth", "J Q W D ID", "yyyy-mm-dd", "yyyy-mm-dd hh24:mi:ss",
    "yyyy-mm-dd hh:mi:ss am", "YYYY年MM月DD日", "YYYYéMM", "YYYY\U0001F600MM", "١", "YYYY\nMM",
    "YYYY\tMM", "Mon, DD Mon YYYY HH24:MI:SS OF", "HH:MI:SS P.M.", "HH:MI:SS p.m.", "HH:MI:SS pm",
    "AD BC A.D. B.C. ad bc a.d. b.c.", "YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"", "%Y-%m-%d", "Y-m-d",
]

MYSQL_COMMON = [
    "%Y-%m-%d", "%Y-%m-%d %H:%i:%s", "%Y-%m-%d %H:%M:%S", "%W %M %Y", "%D %M %Y", "%a %b %e %Y", "%c/%e/%Y",
    "%h:%i %p", "%r", "%T", "%Y-%m-%dT%H:%i:%s.%f", "%X-%V", "%x-%v", "%Y-%U", "%Y-%u", "%Y-%V", "%Y-%v",
    "%X %V %x %v %U %u", "%j", "%k", "%l", "%y", "%f", "%Z", "%z", "100%", "%", "%%", "%%Y", "%Y%", "%-d",
    "%_d", "%#d", "%0d", "%3d", "%Ec", "%:z", "%Y-%m-%d %H:%i:%s.%f", "%d/%m/%Y", "%m/%d/%Y", "%e/%c/%Y",
    "%Y%m%d", "%Y%m%d%H%i%s", "%H:%i", "%h:%i:%s %p", "%I:%i %p", "%l:%i %p", "%k:%i", "%a, %d %b %Y %T",
    "%W, %D of %M %Y", "%b %D, %Y", "%M %e, %Y", "%Y年%m月%d日", "%Yé%m", "%Y\U0001F600%m", "%é",
    "١", "%Y\n%m", "%Y\t%m", "YYYY-MM-DD", "Y-m-d", "%Y-%m-%d %H:%M", "%H:%M:%S", "%s", "%S", "%i",
    "%G-W%V-%u", "%F", "%D", "%R", "%c", "%x", "%X", "%p %P", "%n", "%t", "%A %B", "%C", "%g", "%N", "%q",
]

DOTNET_COMMON = [
    "yyyy-MM-dd", "yyyy-MM-ddTHH:mm:ss", "yyyy-MM-dd'T'HH:mm:ss.fffK", "yyyy-MM-ddTHH:mm:ss.fffffffzzz",
    "yyyy-MM-ddTHH:mm:ss.fffZ", "yyyy-MM-ddTHH:mm:ss.fff'Z'", "dd/MM/yyyy", "MM/dd/yyyy", "dddd, MMMM d, yyyy",
    "ddd, dd MMM yyyy HH:mm:ss zzz", "hh:mm tt", "h:mm t", "HH:mm:ss.FFF", "HH:mm:ss.fff", "ss.FFFFFFF",
    "ss'.'FFF", "ss\\.FFF", "ss FFF", "ss.FFF.", ".FFF", "ss,FFF", "yyyy-MM-dd HH:mm:ss zz", "%z", "zz", "zzz",
    "zzzz", "%K", "KK", "%g", "gg", "yyyy gg", "%y", "yy", "yyy", "yyyyy", "yyyyyyyy", "fffffff", "ffffffff",
    "FFFFFFF", "FFFFFFFF", "%", "%%", "%%d", "\\", "a\\", "'unterminated", "\"unterminated", "\"q\"", "'a\\'b'",
    "'a\\", "YYYY-MM-DD", "yyyy-MM-DD", "yyyy/MM/dd", "HH:mm", "hh:mm", "%h", "%H", "%m", "%s", "%d", "%M",
    "%f", "%F", "%t", "tt", "ttt", "hhh", "HHH", "mmm", "sss", "ddd", "dddd", "ddddd", "MMM", "MMMM", "MMMMM",
    "d MMMM", "MMMM d", "dd MMMM yyyy", "MMMM yyyy", "yyyy MMMM", "%d MMMM", "%%", "\\d", "'d'", "\"d\"",
    "yyyy'年'MM'月'dd'日'", "yyyy年MM月dd日", "yyyyéMM", "yyyy\U0001F600MM", "١", "yyyy\nMM",
    "yyyy\tMM", "%:", "%/", ":", "/", "d/M", "H:m:s", "%A", "AA", "yyyy-MM-dd HH:mm:ss.fffffff", "o", "O", "s",
    "u", "r", "R", "U", "d", "D", "f", "F", "g", "G", "m", "M", "t", "T", "y", "Y", "z", "K", "x", "e", "%e",
]


def moment_patterns():
    out = []
    for c in LETTERS:
        for w in range(1, 7):
            out.append(c * w)
    out += ["S" * w for w in range(7, 11)] + ["Y" * 7]
    out += MOMENT_COMMON + CROSS_LETTERS + LDML_COMMON
    return dedup(out)


def go_patterns():
    out = [chr(c) for c in range(0x21, 0x7F)]
    out += [a + b for a in "0123456789" for b in "0123456789"]
    out += GO_COMMON + CROSS_LETTERS + LDML_COMMON
    return dedup(out)


def php_patterns():
    out = []
    for c in LETTERS:
        out += [c, c * 2, "\\" + c]
    out += PHP_COMMON + CROSS_LETTERS + LDML_COMMON
    return dedup(out)


def pg_patterns():
    out = []
    for k in PG_KEYWORDS:
        out += [k, "FM" + k, k + "TH", k + "th", "FM" + k + "th", "TM" + k, "fm" + k]
    for c in LETTERS:
        out.append(c)
    out += PG_COMMON + CROSS_LETTERS + LDML_COMMON
    return dedup(out)


def mysql_patterns():
    out = []
    for c in LETTERS:
        out.append("%" + c)
    out += MYSQL_COMMON + STRF_COMMON
    return dedup(out)


def dotnet_patterns():
    out = []
    for c in LETTERS:
        for w in range(1, 9):
            out.append(c * w)
        out.append("%" + c)
        out.append("\\" + c)
    out += DOTNET_COMMON + CROSS_LETTERS + LDML_COMMON
    return dedup(out)


SWEEP_MOMENT = [
    "YYYY-MM-DDTHH:mm:ss.SSSZ", "gggg-[W]ww-e GGGG-[W]WW-E", "DDDD d E", "x X", "ZZ", "LLLL llll",
    "Do MMM MMMM ddd dddd dd", "h hh k kk a A", "w W wo Wo gg GG",
]
SWEEP_GO = [
    "2006-01-02T15:04:05.999999999Z07:00", "Mon Jan _2 15:04:05 MST 2006", "002 __2 06 Monday January",
    "-07:00:00 Z070000 -07 Z07", "3:04:05 PM pm 03", "2006-01-02 15:04:05.000 -0700 MST",
]
SWEEP_PHP = [
    "Y-m-d\\TH:i:s.uP", "o-\\WW-N z t L", "D l M F jS", "U B I T e Z O p", "c", "r", "g G h a A v",
]
SWEEP_PG = [
    "YYYY-MM-DD\"T\"HH24:MI:SS.US OF", "IYYY-IW-ID IDDD", "WW W D DDD", "TZ tz TZH:TZM", "Day Month DY MON",
    "HH12 AM CC J Q RM", "SSSS FF3 Y,YYY", "FMDDth FMMonth FMYYYY",
]
SWEEP_MYSQL = [
    "%Y-%m-%d %H:%i:%s.%f", "%X-%V %x-%v %U %u", "%W %a %M %b %D", "%j %w %y %c %e", "%h %l %k %p %r %T",
]
SWEEP_DOTNET = [
    "o", "yyyy-MM-ddTHH:mm:ss.fffffffzzz", "r", "u", "%z zz K", "dddd MMMM tt gg", "F G", "%d %M %y yyyyy",
    "s HH:mm:ss.FFFFFFF", "D f t T",
]

D1B_FAMILIES = [
    ("moment", moment_patterns, SWEEP_MOMENT),
    ("go", go_patterns, SWEEP_GO),
    ("php-date", php_patterns, SWEEP_PHP),
    ("postgres", pg_patterns, SWEEP_PG),
    ("mysql", mysql_patterns, SWEEP_MYSQL),
    ("dotnet", dotnet_patterns, SWEEP_DOTNET),
]


def ext_context_lines():
    lines = []
    for i, (iso, ns, zone, loc) in enumerate(CONTEXTS, 1):
        sec = int(datetime.fromisoformat(iso).replace(tzinfo=timezone.utc).timestamp())
        lines.append(f"c{i:02d}\t{sec}\t{ns}\t{zone}\t{loc}\n")
    for i, (iso, ns, zone, loc) in enumerate(EXT_CONTEXTS, 1):
        sec = int(datetime.fromisoformat(iso).replace(tzinfo=timezone.utc).timestamp())
        lines.append(f"x{i:02d}\t{sec}\t{ns}\t{zone}\t{loc}\ttzif\n")
    return "".join(lines)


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
    out["contexts-ext.tsv"] = ext_context_lines()
    for name, gen, sweep in D1B_FAMILIES:
        out[f"patterns-{name}.txt"] = "".join(esc(p) + "\n" for p in gen())
        out[f"patterns-sweep-{name}.txt"] = "".join(esc(p) + "\n" for p in sweep)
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
