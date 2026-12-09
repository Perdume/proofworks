"""datefmt oracle: PostgreSQL to_char() and MySQL DATE_FORMAT() in Docker.

    python3 -I probe.py postgres|mysql CONTEXTS PATTERNS > out.tsv

The servers run from the image tags pinned in scripts/oracle-pins.env
(ORACLE_POSTGRES_IMAGE, ORACLE_MYSQL_IMAGE) with the host's tz database
mounted over the image's, so the zone rules are the ones every other datefmt
oracle uses. One container per engine is started on first use and left
running (DATEFMT_SQL_KEEP=0 stops it afterwards).

PostgreSQL: to_char(timestamptz, pattern) with the session TimeZone set to
the context's zone. timestamptz holds microseconds: the instant is passed
truncated to them (PostgreSQL's own input would round).

MySQL: DATE_FORMAT(DATETIME(6), pattern) with lc_time_names en_US / en_GB.
MySQL's format has no zone fields and DATETIME has no zone, so the local wall
clock of the context (Python zoneinfo, the system tz database) is passed in,
truncated to microseconds.

A pattern the server rejects prints "!ERR pattern" when every context fails,
else "!ERR format" per failing context.
"""
import os
import subprocess
import sys
import time
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../../../.."))


def pins():
    out = {}
    for line in open(os.path.join(ROOT, "scripts/oracle-pins.env"), encoding="utf-8"):
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            out[k] = v
    return out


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


def sh(*args, **kw):
    r = subprocess.run(args, **kw)
    if r.returncode != 0:
        sys.exit(f"probe.py: {args[0]} {' '.join(args[1:6])} ... failed: {(r.stderr or '')[-2000:]}")
    return r


def container(engine):
    name = f"datefmt-oracle-{engine}"
    img = pins()["ORACLE_POSTGRES_IMAGE" if engine == "postgres" else "ORACLE_MYSQL_IMAGE"]
    running = subprocess.run(["docker", "inspect", "-f", "{{.Config.Image}} {{.State.Running}}", name],
                             capture_output=True, text=True)
    if running.returncode == 0 and running.stdout.strip() == f"{img} true":
        return name
    subprocess.run(["docker", "rm", "-f", name], capture_output=True)
    tz = os.environ.get("TZDIR", "/usr/share/zoneinfo")
    if engine == "postgres":
        sh("docker", "run", "-d", "--name", name, "-e", "POSTGRES_HOST_AUTH_METHOD=trust",
           "-v", f"{tz}:/usr/share/zoneinfo:ro", img, stdout=subprocess.DEVNULL)
        probe = ["docker", "exec", name, "psql", "-U", "postgres", "-Atc", "select 1"]
    else:
        sh("docker", "run", "-d", "--name", name, "-e", "MYSQL_ALLOW_EMPTY_PASSWORD=yes",
           "-v", f"{tz}:/usr/share/zoneinfo:ro", img, stdout=subprocess.DEVNULL)
        probe = ["docker", "exec", name, "mysql", "-uroot", "-h127.0.0.1", "-NBe", "select 1"]
    for _ in range(180):
        if subprocess.run(probe, capture_output=True).returncode == 0:
            return name
        time.sleep(1)
    sys.exit(f"probe.py: {engine} container did not come up")


def utc_text(sec, us):
    t = datetime(1970, 1, 1, tzinfo=timezone.utc) + timedelta(seconds=sec, microseconds=us)
    return t.strftime("%Y-%m-%d %H:%M:%S.%f") + "+00"


def local_text(sec, us, zone):
    t = (datetime(1970, 1, 1, tzinfo=timezone.utc) + timedelta(seconds=sec, microseconds=us)).astimezone(ZoneInfo(zone))
    return t.strftime("%Y-%m-%d %H:%M:%S.%f")


def copy_text(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def copy_unesc(s):
    out, i = [], 0
    table = {"t": "\t", "n": "\n", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "\\": "\\"}
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            i += 1
            out.append(table.get(s[i], s[i]))
        else:
            out.append(c)
        i += 1
    return "".join(out)


ERR = "\x01ERR"


def postgres(ctx, pats):
    name = container("postgres")
    sql = ["\\set ON_ERROR_STOP 1", "SET client_min_messages = warning;",
           "CREATE TEMP TABLE ctx (i int, t timestamptz, z text);",
           "CREATE TEMP TABLE pat (j int, p text);", "COPY ctx FROM STDIN;"]
    for i, (sec, us, zone, _) in enumerate(ctx):
        sql.append(f"{i}\t{utc_text(sec, us)}\t{zone}")
    sql += ["\\.", "COPY pat FROM STDIN;"]
    for j, p in enumerate(pats):
        sql.append(f"{j}\t{copy_text(p)}")
    sql += ["\\.", """
CREATE FUNCTION pg_temp.f(t timestamptz, p text) RETURNS text LANGUAGE plpgsql AS $$
BEGIN RETURN to_char(t, p); EXCEPTION WHEN OTHERS THEN RETURN E'\\x01ERR'; END $$;
CREATE FUNCTION pg_temp.run() RETURNS TABLE (i int, j int, o text) LANGUAGE plpgsql AS $$
DECLARE c record;
BEGIN
  FOR c IN SELECT * FROM ctx ORDER BY ctx.i LOOP
    PERFORM set_config('TimeZone', c.z, true);
    RETURN QUERY SELECT c.i, pat.j, pg_temp.f(c.t, pat.p) FROM pat ORDER BY pat.j;
  END LOOP;
END $$;
BEGIN;
COPY (SELECT * FROM pg_temp.run()) TO STDOUT;
COMMIT;
"""]
    r = sh("docker", "exec", "-i", name, "psql", "-U", "postgres", "-qAt", input="\n".join(sql) + "\n",
           capture_output=True, text=True)
    res = {}
    for line in r.stdout.split("\n"):
        if not line:
            continue
        i, j, o = line.split("\t", 2)
        res[(int(i), int(j))] = None if o == "\\N" else copy_unesc(o)
    return res


def mysql(ctx, pats):
    name = container("mysql")

    def lit(s):
        return "'" + s.replace("\\", "\\\\").replace("'", "''").replace("\n", "\\n").replace("\r", "\\r").replace(
            "\t", "\\t").replace("\x00", "\\0") + "'"

    res = {}
    for locale in ("en_US", "en_GB"):
        idx = [i for i, c in enumerate(ctx) if (c[3] == "en-GB") == (locale == "en_GB")]
        if not idx:
            continue
        sql = [f"SET NAMES utf8mb4; SET lc_time_names = '{locale}';",
               "CREATE DATABASE IF NOT EXISTS datefmt; USE datefmt;",
               "CREATE TEMPORARY TABLE ctx (i int, t datetime(6));",
               "CREATE TEMPORARY TABLE pat (j int, p varchar(400) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin);"]
        for k in range(0, len(idx), 500):
            vals = ",".join(f"({i},'{local_text(ctx[i][0], ctx[i][1], ctx[i][2])}')" for i in idx[k:k + 500])
            sql.append(f"INSERT INTO ctx VALUES {vals};")
        for k in range(0, len(pats), 200):
            vals = ",".join(f"({j},{lit(p)})" for j, p in enumerate(pats[k:k + 200], k))
            sql.append(f"INSERT INTO pat VALUES {vals};")
        sql.append("SELECT ctx.i, pat.j, HEX(DATE_FORMAT(ctx.t, pat.p)) FROM ctx, pat ORDER BY ctx.i, pat.j;")
        r = sh("docker", "exec", "-i", name, "mysql", "-uroot", "-h127.0.0.1", "--default-character-set=utf8mb4",
               "-NB", input="\n".join(sql) + "\n", capture_output=True, text=True)
        for line in r.stdout.split("\n"):
            if not line:
                continue
            i, j, h = line.split("\t")
            res[(int(i), int(j))] = None if h == "NULL" else bytes.fromhex(h).decode("utf-8")
    return res


def main():
    engine, cpath, ppath = sys.argv[1:4]
    ctx = []
    for l in open(cpath, encoding="utf-8"):
        if l.strip():
            f = l.rstrip("\n").split("\t")
            ctx.append((int(f[1]), int(f[2]) // 1000, f[3], f[4]))
    pats = [unesc(l.rstrip("\n")) for l in open(ppath, encoding="utf-8") if l.rstrip("\n")]
    res = (postgres if engine == "postgres" else mysql)(ctx, pats)
    out = []
    for j in range(len(pats)):
        cells = [res.get((i, j)) for i in range(len(ctx))]
        bad = sum(1 for c in cells if c is None or c == ERR)
        if bad == len(ctx):
            out.append("!ERR pattern")
        else:
            out.append("\t".join("!ERR format" if c is None or c == ERR else esc(c) for c in cells))
    sys.stdout.write("\n".join(out) + "\n")
    if os.environ.get("DATEFMT_SQL_KEEP", "1") == "0":
        subprocess.run(["docker", "rm", "-f", f"datefmt-oracle-{engine}"], capture_output=True)


if __name__ == "__main__":
    main()
