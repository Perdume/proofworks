#!/usr/bin/env python3
"""Cut the date/time conversion functions out of pinned database releases.

The harness compiles the upstream text, not a transcription. This script
downloads each pinned release (SHA-256 checked), finds every named function,
macro, table or struct in its original file, and writes them, byte for byte and
in the listed order, to `upstream/<db>/excerpt.<ext>`. Each piece is preceded by
a comment naming the file and line range it came from.

    python3 extract.py            # (re)write upstream/*/excerpt.*
    python3 extract.py --check    # re-extract into memory and compare with the committed files

Downloads are cached in /tmp/fastdate-db-src. Needs network only the first time.
"""
import hashlib
import io
import os
import re
import sys
import tarfile
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
CACHE = "/tmp/fastdate-db-src"

# kind: func  NAME     -- a function definition whose name (or Class::name) starts a line,
#                         or follows the return type on the same line; ends at the first "}" in column 0.
#                         For K&R-style return types on the line above, those lines are included.
#       macro NAME     -- "#define NAME" plus continuation lines.
#       block START    -- from the first line matching regex START to the first line ending in "};".
#       inline NAME    -- like func, for "static inline" helpers in headers.
DBS = {
    "postgres": {
        "release": "PostgreSQL 19.0",
        "url": "https://ftp.postgresql.org/pub/source/v19.0/postgresql-19.0.tar.bz2",
        "sha256": "a89fd70efbad6a08c7dbed8d4872e3af30170d9e5ca9dc7906523be95b4e692d",
        "root": "postgresql-19.0",
        "license": "COPYRIGHT",
        "out": "excerpt.c",
        "items": [
            ("src/include/datatype/timestamp.h", "macro", n)
            for n in [
                "MONTHS_PER_YEAR", "SECS_PER_DAY", "SECS_PER_MINUTE", "MINS_PER_HOUR",
                "USECS_PER_DAY", "USECS_PER_HOUR", "USECS_PER_MINUTE", "USECS_PER_SEC",
                "JULIAN_MINYEAR", "JULIAN_MINMONTH", "JULIAN_MINDAY", "JULIAN_MAXYEAR",
                "JULIAN_MAXMONTH", "JULIAN_MAXDAY", "IS_VALID_JULIAN", "UNIX_EPOCH_JDATE",
                "POSTGRES_EPOCH_JDATE", "DATETIME_MIN_JULIAN", "DATE_END_JULIAN",
                "TIMESTAMP_END_JULIAN", "MIN_TIMESTAMP", "END_TIMESTAMP", "IS_VALID_DATE",
                "IS_VALID_TIMESTAMP",
            ]
        ]
        + [
            ("src/include/utils/datetime.h", "macro", "TMODULO"),
            ("src/include/common/int.h", "inline", "pg_add_s64_overflow"),
            ("src/include/common/int.h", "inline", "pg_mul_s64_overflow"),
            ("src/backend/utils/adt/datetime.c", "func", "date2j"),
            ("src/backend/utils/adt/datetime.c", "func", "j2date"),
            ("src/backend/utils/adt/datetime.c", "func", "j2day"),
            ("src/backend/utils/adt/timestamp.c", "func", "time2t"),
            ("src/backend/utils/adt/timestamp.c", "func", "dt2local"),
            ("src/backend/utils/adt/timestamp.c", "func", "dt2time"),
            ("src/backend/utils/adt/timestamp.c", "func", "timestamp2tm"),
            ("src/backend/utils/adt/timestamp.c", "func", "tm2timestamp"),
        ],
    },
    "sqlite": {
        "release": "SQLite 3.55.0 (amalgamation)",
        "url": "https://www.sqlite.org/2026/sqlite-amalgamation-3550000.zip",
        # sqlite.org publishes SHA3-256 (d1ae05ff...24214); this is the SHA-256 of the same file.
        "sha256": "c3408626159420e3096ff78825648787eb92e3e1250ecbae1ea096cfeb1fd782",
        "root": "sqlite-amalgamation-3550000",
        "license": None,
        "out": "excerpt.c",
        "items": [
            ("sqlite3.c", "block", r"^struct DateTime \{"),
            ("sqlite3.c", "func", "datetimeError"),
            ("sqlite3.c", "func", "computeJD"),
            ("sqlite3.c", "macro", "INT_464269060799999"),
            ("sqlite3.c", "func", "validJulianDay"),
            ("sqlite3.c", "func", "computeYMD"),
            ("sqlite3.c", "func", "computeHMS"),
        ],
    },
    "duckdb": {
        "release": "DuckDB 2.0.1 (source_id 8d78114e90, from the PyPI sdist)",
        "url": "https://files.pythonhosted.org/packages/49/d8/ebb8ff07c617d1a8c25e7f7718a6955d2d5f7e539ec5219be1da478c0a42/duckdb-2.0.1.tar.gz",
        "sha256": "5b3f493140e35b75298ee0fc606d98e3065e8601e64fe81b09326de7a6fd68e0",
        "root": "duckdb-2.0.1/external/duckdb",
        "license": "LICENSE",
        "out": "excerpt.cpp",
        "items": [
            ("src/common/types/date.cpp", "block", r"^const int32_t Date::NORMAL_DAYS\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int32_t Date::CUMULATIVE_DAYS\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int32_t Date::LEAP_DAYS\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int32_t Date::CUMULATIVE_LEAP_DAYS\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int8_t Date::MONTH_PER_DAY_OF_YEAR\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int8_t Date::LEAP_MONTH_PER_DAY_OF_YEAR\[\]"),
            ("src/common/types/date.cpp", "block", r"^const int32_t Date::CUMULATIVE_YEAR_DAYS\[\]"),
            ("src/common/types/date.cpp", "func", "Date::ExtractYearOffset"),
            ("src/common/types/date.cpp", "func", "Date::Convert"),
            ("src/common/types/date.cpp", "func", "Date::TryFromDate"),
            ("src/common/types/date.cpp", "func", "Date::IsLeapYear"),
            ("src/common/types/date.cpp", "func", "Date::IsValid"),
            ("src/common/types/time.cpp", "func", "Time::FromTime"),
            ("src/common/types/time.cpp", "func", "Time::Convert"),
            ("src/common/types/timestamp.cpp", "func", "Timestamp::GetDate"),
            ("src/common/types/timestamp.cpp", "func", "Timestamp::GetTime"),
            ("src/common/types/timestamp.cpp", "func", "Timestamp::TryCombineUnits"),
            ("src/common/types/timestamp.cpp", "func", "Timestamp::TryFromDatetime(date_t date, dtime_t time"),
            ("src/common/types/timestamp.cpp", "func", "Timestamp::Convert(timestamp_t timestamp"),
        ],
    },
    "mariadb": {
        "release": "MariaDB 13.1.2 (stable; the same files in 13.2.1 RC are byte-identical)",
        "url": "https://archive.mariadb.org/mariadb-13.1.2/source/mariadb-13.1.2.tar.gz",
        "sha256": "097bf3b7692ebbe8106a854af4ada1f4ecb0759c93ebd946b536fe9ef78eaa7a",
        "root": "mariadb-13.1.2",
        "license": "COPYING",
        "out": "excerpt.c",
        "items": [
            ("include/my_time.h", "macro", "isleap"),
            ("sql/sql_time.cc", "macro", "MAX_DAY_NUMBER"),
            ("sql-common/my_time.c", "block", r"^uchar days_in_month\[\]"),
            ("sql-common/my_time.c", "func", "calc_days_in_year"),
            ("sql-common/my_time.c", "func", "calc_daynr"),
            ("sql/sql_time.cc", "func", "get_date_from_daynr"),
        ],
    },
}


def fetch(db):
    spec = DBS[db]
    os.makedirs(CACHE, exist_ok=True)
    path = os.path.join(CACHE, os.path.basename(spec["url"]))
    if not os.path.exists(path):
        print(f"download {spec['url']}", file=sys.stderr)
        with urllib.request.urlopen(spec["url"]) as r, open(path + ".part", "wb") as f:
            f.write(r.read())
        os.replace(path + ".part", path)
    data = open(path, "rb").read()
    got = hashlib.sha256(data).hexdigest()
    if got != spec["sha256"]:
        sys.exit(f"{path}: sha256 {got}, expected {spec['sha256']}")
    return path


class Archive:
    def __init__(self, path):
        self.path = path
        if path.endswith(".zip"):
            self.z = zipfile.ZipFile(path)
            self.t = None
        else:
            self.t = tarfile.open(path)
            self.z = None
        self.cache = {}

    def read(self, name):
        if name not in self.cache:
            if self.z:
                self.cache[name] = self.z.read(name)
            else:
                f = self.t.extractfile(name)
                if f is None:
                    sys.exit(f"{self.path}: {name} missing")
                self.cache[name] = f.read()
        return self.cache[name]


def find_one(lines, pred, what):
    hits = [i for i, l in enumerate(lines) if pred(l)]
    if len(hits) != 1:
        sys.exit(f"{what}: {len(hits)} matches (need exactly 1): {[h + 1 for h in hits][:5]}")
    return hits[0]


def cut(lines, kind, name, what):
    if kind == "macro":
        s = find_one(lines, lambda l: re.match(r"#\s*define\s+" + re.escape(name) + r"\b", l), what)
        e = s
        while lines[e].rstrip("\n").endswith("\\"):
            e += 1
        return s, e
    if kind == "block":
        s = find_one(lines, lambda l: re.match(name, l), what)
        e = s
        while not lines[e].rstrip().endswith("};"):
            e += 1
        return s, e
    # func / inline: the line holding "name(" at column 0 or right after a return type
    esc = re.escape(name)
    if "(" not in name:
        esc += r"\s*\("
    pat = re.compile(r"^(?:[A-Za-z_][\w\s\*:<>&]*[\s\*&])?" + esc)

    def is_def(i):
        l = lines[i]
        if not pat.match(l) or l.startswith((" ", "\t", "#", "/", "*")):
            return False
        # a definition: the next "{" or ";" after this line opens a body
        j = i
        while j < len(lines):
            t = lines[j].split("//")[0]
            if "{" in t:
                return True
            if t.rstrip().endswith(";"):
                return False
            j += 1
        return False

    hits = [i for i in range(len(lines)) if is_def(i)]
    if len(hits) != 1:
        sys.exit(f"{what}: {len(hits)} definitions (need exactly 1): {[h + 1 for h in hits][:5]}")
    s = hits[0]
    # K&R: return type (and storage class) on the lines above
    while s > 0 and lines[s - 1].strip() and re.match(r"^[A-Za-z_][\w\s\*]*$", lines[s - 1].rstrip("\n")) \
            and not lines[s - 1].rstrip().endswith((";", "}", "*/")):
        s -= 1
    e = hits[0]
    while not lines[e].startswith("}"):
        e += 1
    return s, e


def excerpt(db):
    spec = DBS[db]
    ar = Archive(fetch(db))
    out = [
        f"/* Excerpt of {spec['release']}, cut by research/fastdate/db/extract.py.\n",
        f" * Source: {spec['url']}\n",
        f" * SHA-256: {spec['sha256']}\n",
        " * Every piece below is the upstream text, unchanged, in the order listed in extract.py. */\n",
    ]
    for rel, kind, name in spec["items"]:
        text = ar.read(f"{spec['root']}/{rel}").decode("utf-8")
        lines = text.splitlines(keepends=True)
        s, e = cut(lines, kind, name, f"{db}:{rel}:{name}")
        out.append(f"\n/* ---- {rel}:{s + 1}-{e + 1} ({kind} {name.split('(')[0]}) ---- */\n")
        out.extend(lines[s : e + 1])
    lic = ar.read(f"{spec['root']}/{spec['license']}") if spec["license"] else None
    return "".join(out).encode("utf-8"), lic


def main():
    check = "--check" in sys.argv[1:]
    bad = 0
    for db, spec in DBS.items():
        data, lic = excerpt(db)
        d = os.path.join(HERE, "upstream", db)
        path = os.path.join(d, spec["out"])
        h = hashlib.sha256(data).hexdigest()
        if check:
            old = open(path, "rb").read() if os.path.exists(path) else b""
            same = old == data
            bad += not same
            print(f"{db}: {spec['out']} {'matches' if same else 'DIFFERS from'} the release ({h[:16]})")
        else:
            os.makedirs(d, exist_ok=True)
            open(path, "wb").write(data)
            if lic:
                open(os.path.join(d, os.path.basename(spec["license"])), "wb").write(lic)
            print(f"{db}: wrote {os.path.relpath(path, HERE)} ({len(data)} bytes, sha256 {h})")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
