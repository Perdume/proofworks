#!/usr/bin/env python3
"""Compare the excerpts with the real databases through SQL.

    fastdate-db sample 3000 > /tmp/sample.tsv
    python3 product_check.py /tmp/sample.tsv [--pg "psql args"] [--sqlite path/to/sqlite3]

Each line of the sample is an input the harness ran through the upstream excerpt,
with the excerpt's answer. This script asks the database the same thing in SQL,
both ways (value -> text and text -> value), and counts disagreements. Missing
engines are skipped and reported as such.

  PostgreSQL  psql (server must be running); date: 'epoch'::date + n and text::date - 'epoch';
              timestamp: '2000-01-01'::timestamp + days + microseconds, and text::timestamp split into
              its date (- 'epoch') and its time of day in microseconds
  SQLite      the sqlite3 CLI; date(n*86400, 'unixepoch') and julianday('Y-M-D')
  DuckDB      the duckdb Python module; DATE '1970-01-01' + n, CAST(text AS DATE),
              make_timestamp(us) and epoch_us(CAST(text AS TIMESTAMP))
"""
import argparse
import re
import shlex
import subprocess
import sys
from decimal import Decimal


def civil(z):
    """Proleptic Gregorian (year, month, day) of unix day z (Hinnant), Python integers."""
    z += 719468
    era = z // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    y = yoe + era * 400
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    d = doy - (153 * mp + 2) // 5 + 1
    m = mp + 3 if mp < 10 else mp - 9
    return (y + (m <= 2), m, d)


def bc(y, m, d, suffix):
    """Text for astronomical year y in the BC/AD convention (no year 0)."""
    return f"{y:04d}-{m:02d}-{d:02d}" if y > 0 else f"{1 - y:04d}-{m:02d}-{d:02d}{suffix}"


def parse_bc(s, suffix):
    # PostgreSQL puts " BC" at the end, DuckDB puts " (BC)" right after the date
    sx = "(" + re.escape(suffix) + ")?"
    m = re.fullmatch(r"(\d+)-(\d\d)-(\d\d)" + sx + r"( \d\d:\d\d:\d\d(?:\.\d+)?)?" + sx, s)
    if not m:
        return None
    y = int(m.group(1))
    y = 1 - y if (m.group(4) or m.group(6)) else y
    t = (0, 0, 0, 0)
    if m.group(5):
        hh, mm, ss = m.group(5).strip().split(":")
        sec, _, frac = ss.partition(".")
        t = (int(hh), int(mm), int(sec), int((frac + "000000")[:6]))
    return (y, int(m.group(2)), int(m.group(3))) + t


class Tally:
    def __init__(self, name):
        self.name, self.n, self.bad, self.ex = name, 0, 0, []

    def add(self, ok, what):
        self.n += 1
        if not ok:
            self.bad += 1
            if len(self.ex) < 5:
                self.ex.append(what)

    def line(self):
        s = f"{self.name}: {self.n} compared, {self.bad} disagree"
        return s + "".join(f"\n    {e}" for e in self.ex)


def load(path):
    rows = {}
    for line in open(path):
        f = line.rstrip("\n").split("\t")
        rows.setdefault(f[0], []).append(f[1:])
    return rows


# ---------------------------------------------------------------- PostgreSQL

PG_FUNCS = r"""
CREATE OR REPLACE FUNCTION pg_temp.d_out(n bigint) RETURNS text LANGUAGE plpgsql AS $$
BEGIN RETURN ('epoch'::date + n::int)::text; EXCEPTION WHEN others THEN RETURN 'rejected'; END $$;
CREATE OR REPLACE FUNCTION pg_temp.d_in(s text) RETURNS text LANGUAGE plpgsql AS $$
BEGIN RETURN (s::date - 'epoch'::date)::text; EXCEPTION WHEN others THEN RETURN 'rejected'; END $$;
CREATE OR REPLACE FUNCTION pg_temp.t_out(k int, us bigint) RETURNS text LANGUAGE plpgsql AS $$
BEGIN RETURN ('2000-01-01'::timestamp + make_interval(days => k) + us * interval '1 microsecond')::text;
EXCEPTION WHEN others THEN RETURN 'rejected'; END $$;
CREATE OR REPLACE FUNCTION pg_temp.t_in(s text) RETURNS text LANGUAGE plpgsql AS $$
BEGIN RETURN ((s::timestamp)::date - 'epoch'::date)::text || ' '
  || (extract(epoch from (s::timestamp)::time) * 1000000)::bigint::text;
EXCEPTION WHEN others THEN RETURN 'rejected'; END $$;
"""



def postgres(rows, psql):
    sql = ["\\set ON_ERROR_STOP 1", "\\pset format unaligned", "\\pset tuples_only on", "SELECT version();", PG_FUNCS]
    plan = []
    for jd, *rest in rows.get("pg.date", []):
        n = int(jd) - 2440588
        y, m, d = civil(n)
        sql.append(f"SELECT pg_temp.d_out({n});")
        sql.append(f"SELECT pg_temp.d_in('{bc(y, m, d, ' BC')}');")
        plan.append(("date", n, rest))
    for dt, *rest in rows.get("pg.ts", []):
        dt = int(dt)
        k, us = divmod(dt, 86400_000_000)
        y, m, d = civil(k + 10957)
        hh, rem = divmod(us, 3600_000_000)
        mi, rem = divmod(rem, 60_000_000)
        ss, frac = divmod(rem, 1_000_000)
        sql.append(f"SELECT pg_temp.t_out({k}, {us});")
        sql.append(f"SELECT pg_temp.t_in('{bc(y, m, d, '')} {hh:02d}:{mi:02d}:{ss:02d}.{frac:06d}{' BC' if y <= 0 else ''}');")
        plan.append(("ts", dt, rest))
    try:
        res = subprocess.run(psql + ["-X", "-q"], input="\n".join(sql) + "\n", capture_output=True, text=True, check=True)
    except (FileNotFoundError, subprocess.CalledProcessError) as e:
        return [f"postgres: skipped ({getattr(e, 'stderr', e)})"]
    out = res.stdout.splitlines()
    version = out[0]
    it = iter(out[1:])
    t_date_out, t_date_in = Tally("pg date -> text ('epoch'::date + n)"), Tally("pg text -> date (text::date - 'epoch')")
    t_ts_out, t_ts_in = Tally("pg timestamp -> text"), Tally("pg text -> timestamp (date - 'epoch', time of day in microseconds)")
    t_text = Tally("pg date text == fastdate::db::Db::Postgres.text")
    for kind, x, rest in plan:
        a, b = next(it), next(it)
        if kind == "date":
            if rest[0] == "rejected":
                t_date_out.add(a == "rejected", f"n={x}: product {a!r}, excerpt rejected")
                t_date_in.add(b == "rejected", f"n={x}: product {b!r}, excerpt rejected")
            else:
                want = tuple(int(v) for v in rest[:3])
                got = parse_bc(a, " BC")
                t_date_out.add(got is not None and got[:3] == want, f"n={x}: product {a!r}, excerpt {want}")
                t_date_in.add(b == str(x), f"n={x}: product {b!r}")
                t_text.add(a == rest[3], f"n={x}: product {a!r}, fastdate::db {rest[3]!r}")
        else:
            if rest[0] == "rejected":
                t_ts_out.add(a == "rejected", f"dt={x}: product {a!r}, excerpt rejected")
                t_ts_in.add(b == "rejected", f"dt={x}: product {b!r}, excerpt rejected")
            else:
                want = tuple(int(v) for v in rest)
                got = parse_bc(a, " BC")
                t_ts_out.add(got == want, f"dt={x}: product {a!r}, excerpt {want}")
                k, us = divmod(x, 86400_000_000)
                t_ts_in.add(b == f"{k + 10957} {us}", f"dt={x}: product {b!r}, expected '{k + 10957} {us}'")
    return [f"postgres: {version}"] + [t.line() for t in (t_date_out, t_date_in, t_text, t_ts_out, t_ts_in)]


# ---------------------------------------------------------------- SQLite


def sqlite(rows, cli):
    plan, sql = [], ["SELECT sqlite_version();"]
    for n, *rest in rows.get("sqlite.date", []):
        sql.append(f"SELECT coalesce(date({int(n)} * 86400, 'unixepoch'), 'NULL');")
        plan.append(("date", int(n), rest))
    for y, m, d, ijd in rows.get("sqlite.jd", []):
        y, m, d = int(y), int(m), int(d)
        text = f"{'-' if y < 0 else ''}{abs(y):04d}-{m:02d}-{d:02d}"
        sql.append(f"SELECT coalesce(julianday('{text}'), 'NULL');")
        plan.append(("jd", text, ijd))
    try:
        res = subprocess.run([cli, ":memory:"], input="\n".join(sql) + "\n", capture_output=True, text=True, check=True)
    except (FileNotFoundError, subprocess.CalledProcessError) as e:
        return [f"sqlite: skipped ({e})"]
    out = res.stdout.splitlines()
    it = iter(out[1:])
    t_out, t_in = Tally("sqlite date(n*86400, 'unixepoch')"), Tally("sqlite julianday('Y-M-D')")
    t_text = Tally("sqlite date text == fastdate::db::Db::Sqlite.text")
    for kind, x, rest in plan:
        a = next(it)
        if kind == "date":
            if rest[0] == "NULL":
                t_out.add(a == "NULL", f"n={x}: product {a!r}, excerpt NULL")
            else:
                mm = re.fullmatch(r"(-?)(\d+)-(\d\d)-(\d\d)", a)
                got = mm and ((-1 if mm.group(1) else 1) * int(mm.group(2)), int(mm.group(3)), int(mm.group(4)))
                t_out.add(got == tuple(int(v) for v in rest[:3]), f"n={x}: product {a!r}, excerpt {rest}")
                if x > -2440588:  # JD 0: date(0*86400 ...) is noon of -4713-11-24, its midnight is out of range
                    t_text.add(a == rest[3], f"n={x}: product {a!r}, fastdate::db {rest[3]!r}")
        else:
            if rest == "NULL":
                t_in.add(a == "NULL", f"{x}: product {a!r}, excerpt NULL")
            else:
                t_in.add(a != "NULL" and Decimal(a) == Decimal(int(rest)) / 86400000, f"{x}: product {a!r}, excerpt iJD {rest}")
    return [f"sqlite: {out[0]} ({cli})", t_out.line(), t_in.line(), t_text.line()]


# ---------------------------------------------------------------- DuckDB


def duckdb_check(rows):
    try:
        import duckdb
    except ImportError:
        return ["duckdb: skipped (no duckdb module)"]
    con = duckdb.connect()
    version = con.execute("SELECT version(), (SELECT source_id FROM pragma_version())").fetchone()

    def q(sql):
        try:
            v = con.execute(sql).fetchone()[0]
            return "NULL" if v is None else str(v)
        except Exception as e:
            return "error: " + str(e).splitlines()[0][:80]

    t_out, t_in = Tally("duckdb DATE '1970-01-01' + n"), Tally("duckdb CAST(text AS DATE)")
    t_text = Tally("duckdb date text == fastdate::db::Db::DuckDb.text")
    for n, y, m, d, back, txt in rows.get("duckdb.date", []):
        n, y, m, d = int(n), int(y), int(m), int(d)
        a = q(f"SELECT (DATE '1970-01-01' + {n})::VARCHAR")
        got = parse_bc(a, " (BC)")
        if abs(n) == 2**31 - 1:  # +-infinity: date + integer refuses to produce them
            t_out.add(a.startswith("error"), f"n={n}: product {a!r}, expected an error (infinity)")
        else:
            t_out.add(got is not None and got[:3] == (y, m, d), f"n={n}: product {a!r}, excerpt {(y, m, d)}")
            t_text.add(a == txt, f"n={n}: product {a!r}, fastdate::db {txt!r}")
        b = q(f"SELECT CAST('{bc(y, m, d, ' (BC)')}' AS DATE) - DATE '1970-01-01'")
        t_in.add((b == back) or (back == "rejected" and b.startswith("error")), f"{bc(y, m, d, ' (BC)')}: product {b!r}, excerpt {back}")
    t_ts, t_tsin = Tally("duckdb make_timestamp(us)"), Tally("duckdb CAST(text AS TIMESTAMP)")
    for ts, *rest in rows.get("duckdb.ts", []):
        ts = int(ts)
        want = tuple(int(v) for v in rest)
        a = q(f"SELECT make_timestamp(CAST('{ts}' AS BIGINT))::VARCHAR")
        got = parse_bc(a, " (BC)")
        t_ts.add(got == want, f"us={ts}: product {a!r}, excerpt {want}")
        y, m, d, hh, mi, ss, us = want
        text = f"{bc(y, m, d, ' (BC)')} {hh:02d}:{mi:02d}:{ss:02d}.{us:06d}"
        b = q(f"SELECT epoch_us(CAST('{text}' AS TIMESTAMP))")
        t_tsin.add(b == str(ts), f"{text}: product {b!r}, excerpt {ts}")
    return [f"duckdb: {version[0]} ({version[1]})"] + [t.line() for t in (t_out, t_in, t_text, t_ts, t_tsin)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("sample")
    ap.add_argument("--pg", default="psql -h /tmp -p 5433 -U postgres")
    ap.add_argument("--sqlite", default="sqlite3")
    a = ap.parse_args()
    rows = load(a.sample)
    lines = postgres(rows, shlex.split(a.pg)) + sqlite(rows, a.sqlite) + duckdb_check(rows)
    print("\n".join(lines))


if __name__ == "__main__":
    main()
