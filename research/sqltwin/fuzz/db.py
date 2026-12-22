"""The two servers: connections, scratch tables and a loop that asks one expression about many
rows, an error in one row leaving the others alone."""
import datetime
import os
from decimal import Decimal

import oracledb
import psycopg

from wire import Err, Ivl, Time, datetime_of, time_of

oracledb.defaults.fetch_decimals = True

ORACLE_DSN = os.environ.get("FUZZ_ORACLE", "127.0.0.1:1521/FREEPDB1")
PG_DSN = os.environ.get("FUZZ_PG", "host=127.0.0.1 user=postgres password=pw dbname=fz")

# Columns of the argument table: kind, how many, type in each server.
KINDS = {
    "s": (4, "VARCHAR2(400 CHAR)", "text"),
    "n": (4, "NUMBER", "numeric"),
    "i": (4, "NUMBER(19)", "bigint"),
    "d": (3, "DATE", "date"),
    "t": (3, "TIMESTAMP(6)", "timestamp(6)"),
    "v": (2, None, "interval"),
}


class Oracle:
    name = "oracle"

    def __init__(self, tag=""):
        self.c = oracledb.connect(user="fz", password="pw", dsn=ORACLE_DSN)
        self.k = self.c.cursor()
        self.tag = tag

    def run(self, sql, *a):
        self.k.execute(sql, *a)

    def drop(self, t):
        self.run("DROP TABLE IF EXISTS %s PURGE" % t)

    def rows(self, sql):
        """The rows of a query as values, or the error it ends in."""
        try:
            self.k.execute(sql)
            return [tuple(from_oracle(v) for v in r) for r in self.k.fetchall()]
        except oracledb.DatabaseError as e:
            return Err("ORA-%05d" % e.args[0].code)

    def bulk_open(self):
        cols = ["%s%d %s" % (k, i, o) for k, (n, o, _) in KINDS.items() if o for i in range(n)]
        self.drop("fa%s" % self.tag)
        self.drop("fr%s" % self.tag)
        self.run("CREATE TABLE fa%s (id NUMBER PRIMARY KEY, %s)" % (self.tag, ", ".join(cols)))
        self.run("CREATE GLOBAL TEMPORARY TABLE fr%s (id NUMBER, s VARCHAR2(4000), n NUMBER, e NUMBER) "
                 "ON COMMIT DELETE ROWS" % self.tag)

    def bulk(self, expr, cols, out, args):
        """`expr` over the columns `cols` for every tuple of `args`; `out` is the result's kind."""
        t = self.tag
        # A cursor of its own: input sizes left over from a refused call would spoil the next one.
        self.k = self.c.cursor()
        self.k.outputtypehandler = lossy_text
        self.c.rollback()
        self.run("DELETE FROM fa%s" % t)
        names = ", ".join(["id"] + cols)
        binds = ", ".join(":%d" % (i + 1) for i in range(len(cols) + 1))
        self.k.setinputsizes(*[None] + [TO_ORACLE[c[0]] for c in cols])
        self.k.executemany("INSERT INTO fa%s (%s) VALUES (%s)" % (t, names, binds),
                           [(i,) + tuple(to_oracle(v) for v in a) for i, a in enumerate(args)])
        if out == "b":
            expr, out = "CASE WHEN %s THEN 1 WHEN NOT (%s) THEN 0 END" % (expr, expr), "n"
            flag = True
        else:
            flag = False
        if out == "t":
            # As text: the driver has no dates before Christ.
            expr = "TO_CHAR(CAST(%s AS TIMESTAMP(6)), 'SYYYY-MM-DD HH24:MI:SS.FF6')" % expr
        put = "s" if out == "t" else out
        self.run("BEGIN FOR r IN (SELECT id FROM fa%s) LOOP BEGIN "
                 "INSERT INTO fr%s (id, %s) SELECT id, %s FROM fa%s WHERE id = r.id; "
                 "EXCEPTION WHEN OTHERS THEN DECLARE c NUMBER := SQLCODE; BEGIN INSERT INTO fr%s (id, e) VALUES (r.id, c); END; "
                 "END; END LOOP; END;" % (t, t, put, expr, t, t))
        self.k.execute("SELECT id, %s, e FROM fr%s" % (put, t))
        res = [None] * len(args)
        for i, v, e in self.k.fetchall():
            v = Err("ORA-%05d" % -int(e)) if e is not None else time_ora(v) if out == "t" and v else from_oracle(v)
            res[int(i)] = bool(v) if flag and isinstance(v, Decimal) else v
        self.c.commit()
        return res


TO_ORACLE = {
    "s": oracledb.DB_TYPE_VARCHAR, "n": oracledb.DB_TYPE_NUMBER, "i": oracledb.DB_TYPE_NUMBER,
    "d": oracledb.DB_TYPE_DATE, "t": oracledb.DB_TYPE_TIMESTAMP,
}


def lossy_text(cur, m):
    """CHR can make bytes that are no text."""
    if m.type_code is oracledb.DB_TYPE_VARCHAR:
        return cur.var(m.type_code, m.internal_size, cur.arraysize, encoding_errors="replace")
    return None


def to_oracle(v):
    return datetime_of(v) if isinstance(v, Time) else v


def time_ora(t):
    if t[0] == "-":
        return t
    return time_of(datetime.datetime.fromisoformat(t[1:]))


def from_oracle(v):
    if isinstance(v, datetime.datetime):
        return time_of(v)
    if isinstance(v, datetime.timedelta):
        us = v // datetime.timedelta(microseconds=1)
        sign = -1 if us < 0 else 1
        return Ivl(0, sign * (abs(us) // 86_400_000_000), sign * (abs(us) % 86_400_000_000))
    if isinstance(v, oracledb.IntervalYM):
        return Ivl(v.years * 12 + v.months, 0, 0)
    if isinstance(v, int) and not isinstance(v, bool):
        return Decimal(v)
    return v


IVL_PARTS = ("(extract(year from {0})*12 + extract(month from {0}))::bigint || ',' || extract(day from {0})::bigint || ',' || "
             "(extract(hour from {0})::bigint*3600000000 + extract(minute from {0})::bigint*60000000 + extract(microseconds from {0})::bigint)")


class Postgres:
    name = "postgres"

    def __init__(self, tag=""):
        self.c = psycopg.connect(PG_DSN, autocommit=True)
        self.k = self.c.cursor()
        self.tag = tag

    def run(self, sql, *a):
        self.k.execute(sql, *a)

    def drop(self, t):
        self.run("DROP TABLE IF EXISTS %s" % t)

    def rows(self, sql):
        try:
            self.k.execute(sql)
            return [tuple(from_pg(v) for v in r) for r in self.k.fetchall()]
        except psycopg.Error as e:
            return Err(e.sqlstate or type(e).__name__)

    def bulk_open(self):
        cols = ["%s%d %s" % (k, i, p) for k, (n, _, p) in KINDS.items() for i in range(n)]
        self.run("SET client_min_messages = warning")
        self.drop("fa%s" % self.tag)
        self.drop("fr%s" % self.tag)
        self.run("CREATE UNLOGGED TABLE fa%s (id int PRIMARY KEY, %s)" % (self.tag, ", ".join(cols)))
        self.run("CREATE UNLOGGED TABLE fr%s (id int, v text, e text)" % self.tag)

    def bulk(self, expr, cols, out, args):
        t = self.tag
        self.run("TRUNCATE fa%s, fr%s" % (t, t))
        with self.k.copy("COPY fa%s (%s) FROM STDIN" % (t, ", ".join(["id"] + cols))) as cp:
            for i, a in enumerate(args):
                cp.write_row([i] + [to_pg(v) for v in a])
        if out == "v":
            expr = "(SELECT %s FROM (SELECT %s AS x) q)" % (IVL_PARTS.format("x"), expr)
        else:
            expr = "(%s)::text" % expr
        self.run("DO $do$ DECLARE r record; BEGIN FOR r IN SELECT id FROM fa%s LOOP BEGIN "
                 "INSERT INTO fr%s SELECT id, %s, NULL FROM fa%s WHERE id = r.id; "
                 "EXCEPTION WHEN OTHERS THEN INSERT INTO fr%s VALUES (r.id, NULL, SQLSTATE); "
                 "END; END LOOP; END $do$" % (t, t, expr, t, t))
        self.k.execute("SELECT id, v, e FROM fr%s" % t)
        res = [None] * len(args)
        for i, v, e in self.k.fetchall():
            res[i] = Err(e) if e is not None else None if v is None else FROM_PG[out](v)
        return res


def ivl_pg(t):
    return Ivl(*map(int, t.split(",")))


def time_pg(t):
    if t.endswith(" BC") or len(t.split("-")[0]) > 4 or "infinity" in t:
        return t
    return time_of(datetime.datetime.fromisoformat(t))


FROM_PG = {"s": str, "n": Decimal, "t": time_pg, "b": lambda t: t in ("t", "true"), "v": ivl_pg}


def to_pg(v):
    if isinstance(v, Time):
        return datetime_of(v)
    if isinstance(v, Ivl):
        return "%d months %d days %d microseconds" % v
    return v


def from_pg(v):
    if isinstance(v, datetime.date):
        return time_of(v)
    if isinstance(v, int) and not isinstance(v, bool):
        return Decimal(v)
    return v
