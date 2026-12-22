"""The real databases behind the corpus: Oracle and PostgreSQL (../FORMAT.md, "실제 DB").

A `Db` holds one schema per case-file schema and runs statements the way an
application does: named parameters are bound (text as VARCHAR2 / varchar, not as
a literal), the clock is pinned, and every value comes back in the notation of
the results files. Needs `oracledb` and `psycopg` (requirements.txt) and the
servers of up.sh.
"""
import datetime
import decimal
import os
import re
from dataclasses import dataclass, field

import oracledb
import psycopg

import casefile

ORACLE_DSN = os.environ.get("SQLTWIN_ORACLE", "127.0.0.1:1521/FREEPDB1")
PG_DSN = os.environ.get("SQLTWIN_PG", "host=127.0.0.1 port=5432 user=postgres password=pw")


@dataclass
class Result:
    """Rows in the notation of the results files, or an error."""

    cols: list = field(default_factory=list)  # (name, type)
    rows: list = field(default_factory=list)  # tuples of str | None
    error: str = ""  # "ORA-01476" / "22012"
    message: str = ""
    tagged: bool = False  # rows of several tables, the table's name in front (DML)

    def key(self):
        return self.error or (tuple(t for _, t in self.cols), tuple(self.rows))


def number_text(v):
    """A number as the database gave it, without an exponent."""
    if isinstance(v, float):
        if v != v or v in (float("inf"), float("-inf")):
            return {"nan": "NaN", "inf": "Infinity", "-inf": "-Infinity"}[str(v)]
        v = decimal.Decimal(repr(v))
        if v == v.to_integral_value():
            v = v.quantize(decimal.Decimal(1)) if abs(v) < decimal.Decimal(10) ** 27 else v
    t = format(decimal.Decimal(v), "f") if not isinstance(v, int) else str(v)
    return "0" if t in ("-0", "-0.0") else t


def time_text(v):
    """`YYYY-MM-DD HH:MI:SS[.ffffff]`, days included."""
    if not isinstance(v, datetime.datetime):
        v = datetime.datetime(v.year, v.month, v.day)
    t = "%04d-%02d-%02d %02d:%02d:%02d" % (v.year, v.month, v.day, v.hour, v.minute, v.second)
    return t + (".%06d" % v.microsecond if v.microsecond else "")


def interval_text(months, days, micros):
    """`<months>m <days>d <seconds>s`."""
    sec = decimal.Decimal(micros) / 1000000
    return "%dm %dd %ss" % (months, days, format(sec.normalize(), "f") if sec else "0")


def pin_clock(sql, dialect, now):
    """Replace the clock functions by the moment `now` (`2026-12-22 10:00:00.654321 +09:00`)."""
    if not now:
        return sql
    stamp, _, zone = now.rpartition(" ") if now.count(" ") == 2 else (now, "", "+09:00")
    whole = stamp.split(".")[0]
    day = stamp[:10]
    ora_date = "TO_DATE('%s', 'YYYY-MM-DD HH24:MI:SS')" % whole
    table = {
        "oracle": {
            "sysdate": ora_date,
            "current_date": ora_date,
            "systimestamp": "TO_TIMESTAMP_TZ('%s %s', 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')" % (stamp, zone),
            "current_timestamp": "TO_TIMESTAMP_TZ('%s %s', 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')" % (stamp, zone),
            "localtimestamp": "TO_TIMESTAMP('%s', 'YYYY-MM-DD HH24:MI:SS.FF')" % stamp,
        },
        "pg": {
            "current_date": "DATE '%s'" % day,
            "current_timestamp": "TIMESTAMPTZ '%s%s'" % (stamp, zone),
            "localtimestamp": "TIMESTAMP '%s'" % stamp,
            "now": "TIMESTAMPTZ '%s%s'" % (stamp, zone),
            "clock_timestamp": "TIMESTAMPTZ '%s%s'" % (stamp, zone),
            "statement_timestamp": "TIMESTAMPTZ '%s%s'" % (stamp, zone),
            "transaction_timestamp": "TIMESTAMPTZ '%s%s'" % (stamp, zone),
        },
    }[dialect]
    out, toks, i = [], list(casefile.tokens(sql)), 0
    while i < len(toks):
        kind, text = toks[i]
        low = text.lower()
        prev = next((t for k, t in reversed(toks[:i]) if k not in ("space", "comment")), "")
        if kind != "word" or low not in table or prev == ".":
            out.append(text)
            i += 1
            continue
        j = i + 1
        while j < len(toks) and toks[j][0] in ("space", "comment"):
            j += 1
        call = j < len(toks) and toks[j][1] == "("
        args = ""
        if call:
            k = j + 1
            while toks[k][1] != ")":
                args += toks[k][1]
                k += 1
        if low in ("now", "clock_timestamp", "statement_timestamp", "transaction_timestamp"):
            if not call or args.strip():
                out.append(text)
                i += 1
                continue
            out.append(table[low])
            i = k + 1
        elif call and low != "sysdate" and args.strip().isdigit():
            kindname = {"localtimestamp": "timestamp(%s)", "current_timestamp": "timestamp(%s) with time zone"}[low]
            out.append("CAST(%s AS %s)" % (table[low], kindname % args.strip()))
            i = k + 1
        else:
            out.append(table[low])
            i += 1
    return "".join(out)


class Oracle:
    """One Oracle user per schema."""

    dialect = "oracle"

    def __init__(self, tag=""):
        self.tag = tag
        self.conns = {}
        self.tables = {}

    def _admin(self):
        return oracledb.connect(user="system", password="pw", dsn=ORACLE_DSN)

    def version(self):
        with self._admin() as con, con.cursor() as cur:
            cur.execute("SELECT banner_full FROM v$version")
            banner = cur.fetchone()[0]
        return banner.split(" Release")[0] + " " + banner.rsplit("Version ", 1)[1].strip()

    def user(self, schema):
        return ("ST_%s%s" % (schema, self.tag)).upper().replace("-", "_").replace(".", "_")

    def create(self, schema, ddl):
        """(Re)create the schema's user and tables."""
        user = self.user(schema)
        with self._admin() as con, con.cursor() as cur:
            cur.execute("SELECT COUNT(*) FROM all_users WHERE username = :u", u=user)
            if cur.fetchone()[0]:
                cur.execute('DROP USER "%s" CASCADE' % user)
            cur.execute('CREATE USER "%s" IDENTIFIED BY st DEFAULT TABLESPACE users QUOTA UNLIMITED ON users' % user)
            cur.execute('GRANT CREATE SESSION, CREATE TABLE, CREATE VIEW, CREATE SEQUENCE, CREATE PROCEDURE, CREATE TYPE TO "%s"' % user)
        con = self.connect(schema)
        with con.cursor() as cur:
            for stmt in casefile.split_statements(ddl):
                cur.execute(stmt)
        self.tables.pop(schema, None)

    def connect(self, schema):
        if schema not in self.conns:
            con = oracledb.connect(user='"%s"' % self.user(schema), password="st", dsn=ORACLE_DSN)
            con.stmtcachesize = 400
            with con.cursor() as cur:
                cur.execute("ALTER SESSION SET TIME_ZONE = '+09:00'")
            self.conns[schema] = con
        return self.conns[schema]

    def catalog(self, schema):
        """{table: [(column, type, length, precision, scale, not null)]} and {table: [[key columns]]}."""
        if schema not in self.tables:
            cols, keys = {}, {}
            with self.connect(schema).cursor() as cur:
                cur.execute(
                    "SELECT c.table_name, c.column_name, c.data_type, c.char_length, c.data_precision, c.data_scale, c.nullable "
                    "FROM user_tab_columns c JOIN user_tables t ON t.table_name = c.table_name ORDER BY c.table_name, c.column_id")
                for t, c, ty, n, p, s, nul in cur.fetchall():
                    n, p, s = (None if x is None else int(x) for x in (n, p, s))
                    cols.setdefault(t.lower(), []).append((c.lower(), re.sub(r"\(.*", "", ty).lower(), n, p, s, nul == "N"))
                cur.execute(
                    "SELECT k.table_name, k.constraint_name, c.column_name FROM user_constraints k "
                    "JOIN user_cons_columns c ON c.constraint_name = k.constraint_name "
                    "WHERE k.constraint_type IN ('P', 'U') ORDER BY k.constraint_type, k.constraint_name, c.position")
                for t, k, c in cur.fetchall():
                    keys.setdefault(t.lower(), {}).setdefault(k, []).append(c.lower())
            self.tables[schema] = cols, {t: list(k.values()) for t, k in keys.items()}
        return self.tables[schema]

    def load(self, schema, rows):
        """Insert [(table, {column: value})] in order, inside the open transaction."""
        with self.connect(schema).cursor() as cur:
            for table, row in rows:
                names = list(row)
                vals = [self._bind(row[n]) for n in names]
                if any(isinstance(v, datetime.datetime) and v.microsecond for v in vals):
                    cur.setinputsizes(*[oracledb.DB_TYPE_TIMESTAMP if isinstance(v, datetime.datetime) else None for v in vals])
                cur.execute(
                    "INSERT INTO %s (%s) VALUES (%s)" % (table, ", ".join(names), ", ".join(":%d" % (i + 1) for i in range(len(names)))),
                    vals)

    @staticmethod
    def _bind(v):
        if isinstance(v, datetime.date) and not isinstance(v, datetime.datetime):
            return datetime.datetime(v.year, v.month, v.day)
        return v

    def rollback(self, schema):
        self.connect(schema).rollback()

    def sessions(self, schema, settings):
        """Apply `NAME=value` settings and return the ones that undo them."""
        undo = []
        with self.connect(schema).cursor() as cur:
            for s in settings:
                name, _, val = s.partition("=")
                cur.execute("SELECT value FROM nls_session_parameters WHERE parameter = :p", p=name.upper())
                old = cur.fetchone()
                cur.execute("ALTER SESSION SET %s = '%s'" % (name, val))
                if old:
                    undo.insert(0, "%s=%s" % (name, old[0]))
        return undo

    def run(self, schema, sql, binds=None, now="", after=()):
        """Execute one statement. With `after`, return the rows of those tables instead."""
        con = self.connect(schema)
        sql = pin_clock(sql, "oracle", now)
        used = {k: self._bind(binds[k]) for k in casefile.params_of(sql)}
        with con.cursor() as cur:
            cur.arraysize = cur.prefetchrows = 100
            try:
                cur.execute("SAVEPOINT q")
                if any(isinstance(v, datetime.datetime) for v in used.values()):
                    cur.setinputsizes(**{k: oracledb.DB_TYPE_TIMESTAMP for k, v in used.items() if isinstance(v, datetime.datetime)})
                cur.execute(sql, used)
                if after:
                    out = Result(tagged=True)
                    for t in after:
                        cur.execute("SELECT * FROM " + t)
                        r = self._fetch(cur)
                        out.cols.extend((t + "." + c, ty) for c, ty in r.cols)
                        out.rows.extend((t,) + row for row in r.rows)
                    cur.execute("ROLLBACK TO q")
                    return out
                return self._fetch(cur)
            except oracledb.Error as e:
                err = e.args[0]
                code = getattr(err, "full_code", "") or "ORA"
                try:
                    cur.execute("ROLLBACK TO q")
                except oracledb.Error:
                    pass
                return Result(error=code, message=" ".join(str(err.message).split(" Help: ")[0].split("\nHelp: ")[0].split())[:200])

    def _fetch(self, cur):
        out = Result()
        kinds = []
        for d in cur.description:
            ty = d.type_code.name.replace("DB_TYPE_", "").lower()
            ty = {"varchar": "varchar2", "nvarchar": "nvarchar2", "timestamp_tz": "timestamptz", "timestamp_ltz": "timestampltz"}.get(ty, ty)
            kinds.append(ty)
            out.cols.append((d.name, ty))
        for row in cur.fetchall():
            out.rows.append(tuple(self._text(v, k) for v, k in zip(row, kinds)))
        return out

    @staticmethod
    def _text(v, kind):
        if v is None:
            return None
        if isinstance(v, bool):
            return "true" if v else "false"
        if isinstance(v, (int, float, decimal.Decimal)):
            return number_text(v)
        if isinstance(v, datetime.timedelta):
            us = (v.days * 86400 + v.seconds) * 1000000 + v.microseconds
            sign = -1 if us < 0 else 1
            d, r = divmod(abs(us), 86400000000)
            return interval_text(0, sign * d, sign * r)
        if isinstance(v, (datetime.datetime, datetime.date)):
            return time_text(v)
        if isinstance(v, bytes):
            return v.hex()
        if isinstance(v, oracledb.IntervalYM):
            return interval_text(v.years * 12 + v.months, 0, 0)
        return str(v)


class IntervalText(psycopg.adapt.Loader):
    """`interval` in the notation of the results files (needs intervalstyle = iso_8601)."""

    PART = re.compile(r"(-?[\d.]+)([YMWDHS])")

    def load(self, data):
        text = bytes(data).decode()
        day, _, clock = text[1:].partition("T")
        months = days = 0
        sec = decimal.Decimal(0)
        for n, u in self.PART.findall(day):
            if u == "Y":
                months += int(n) * 12
            elif u == "M":
                months += int(n)
            else:
                days += int(n)
        for n, u in self.PART.findall(clock):
            sec += decimal.Decimal(n) * {"H": 3600, "M": 60, "S": 1}[u]
        return _Interval(interval_text(months, days, int(sec * 1000000)))


class _Interval(str):
    pass


class Pg:
    """One PostgreSQL schema per schema, in the database `sqltwin` (collation C)."""

    dialect = "pg"

    def __init__(self, tag=""):
        self.tag = tag
        self.conns = {}

    def version(self):
        with psycopg.connect(PG_DSN) as con:
            return " ".join(con.execute("SELECT version()").fetchone()[0].split()[:2])

    def user(self, schema):
        return ("st_%s%s" % (schema, self.tag)).lower().replace("-", "_").replace(".", "_")

    def create(self, schema, ddl):
        """(Re)create the schema and its tables."""
        con = self.connect(schema)
        name = self.user(schema)
        con.execute('DROP SCHEMA IF EXISTS "%s" CASCADE' % name)
        con.execute('CREATE SCHEMA "%s"' % name)
        for stmt in casefile.split_statements(ddl):
            con.execute(stmt)
        con.commit()

    def connect(self, schema):
        if schema not in self.conns:
            con = psycopg.connect(PG_DSN + " dbname=sqltwin", cursor_factory=psycopg.RawCursor, prepare_threshold=None)
            con.adapters.register_loader("interval", IntervalText)
            for s in ("SET search_path = \"%s\", public" % self.user(schema), "SET TIME ZONE 'Asia/Seoul'",
                      "SET intervalstyle = 'iso_8601'", "SET client_min_messages = error", "SET extra_float_digits = 1"):
                con.execute(s)
            con.commit()
            self.conns[schema] = con
        return self.conns[schema]

    def load(self, schema, rows):
        con = self.connect(schema)
        with con.cursor() as cur:
            for table, row in rows:
                names = list(row)
                # Literals, as in the witness: the column decides the type.
                cur.execute("INSERT INTO %s (%s) VALUES (%s)" % (table, ", ".join(names), ", ".join(casefile.literal(row[n]) for n in names)))

    def rollback(self, schema):
        self.connect(schema).rollback()

    def sessions(self, schema, settings):
        undo = []
        con = self.connect(schema)
        for s in settings:
            name, _, val = s.partition("=")
            if name == "stringtype":
                undo.insert(0, "stringtype=" + getattr(self, "stringtype", "varchar"))
                self.stringtype = val
                continue
            old = con.execute("SELECT current_setting($1)", [name]).fetchone()[0]
            con.execute("SELECT set_config($1, $2, false)", [name, val])
            undo.insert(0, "%s=%s" % (name, old))
        con.commit()
        return undo

    def bound(self, v):
        """A parameter as pgjdbc sends it: typed, not an untyped literal."""
        if v is None:
            return "CAST(NULL AS varchar)"
        if isinstance(v, str):
            if getattr(self, "stringtype", "varchar") == "unspecified":
                return casefile.literal(v)
            return "CAST(%s AS varchar)" % casefile.literal(v)
        if isinstance(v, decimal.Decimal):
            if v == v.to_integral_value() and v.as_tuple().exponent == 0:
                return "CAST(%s AS %s)" % (v, "integer" if abs(v) < 2 ** 31 else "bigint")
            return "CAST(%s AS numeric)" % format(v, "f")
        return "CAST(%s AS timestamp)" % casefile.literal(v).split(" ", 1)[1]

    def inline(self, sql, binds):
        return "".join(self.bound(binds[t[1:]]) if k == "param" else t for k, t in casefile.tokens(sql))

    def run(self, schema, sql, binds=None, now="", after=()):
        con = self.connect(schema)
        sql = self.inline(pin_clock(sql, "pg", now), binds or {})
        with con.cursor() as cur:
            cur.execute("SAVEPOINT q")
            try:
                cur.execute(sql)
                if after:
                    out = Result(tagged=True)
                    for t in after:
                        cur.execute("SELECT * FROM " + t)
                        r = self._fetch(cur)
                        out.cols.extend((t + "." + c, ty) for c, ty in r.cols)
                        out.rows.extend((t,) + row for row in r.rows)
                    cur.execute("ROLLBACK TO q")
                    return out
                return self._fetch(cur)
            except psycopg.Error as e:
                cur.execute("ROLLBACK TO q")
                return Result(error=e.sqlstate or "ERROR", message=" ".join(str(e.diag.message_primary or e).split())[:200])

    def _fetch(self, cur):
        out = Result()
        reg = cur.connection.adapters.types
        for d in cur.description:
            info = reg.get(d.type_code)
            out.cols.append((d.name, info.name if info else "oid%d" % d.type_code))
        for row in cur.fetchall():
            out.rows.append(tuple(self._text(v) for v in row))
        return out

    @staticmethod
    def _text(v):
        if v is None:
            return None
        if isinstance(v, bool):
            return "true" if v else "false"
        if isinstance(v, (int, float, decimal.Decimal)):
            return number_text(v)
        if isinstance(v, datetime.datetime) and v.tzinfo is not None:
            return time_text(v.astimezone(datetime.timezone(datetime.timedelta(hours=9))).replace(tzinfo=None))
        if isinstance(v, (datetime.datetime, datetime.date)):
            return time_text(v)
        if isinstance(v, bytes):
            return v.hex()
        if isinstance(v, (list, dict)):
            return repr(v)
        return str(v)


oracledb.defaults.fetch_decimals = True
oracledb.defaults.fetch_lobs = False
