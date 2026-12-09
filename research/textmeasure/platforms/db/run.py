"""Database column oracle: insert every case of cases.txt into real columns
and record what the database did.

  python3 -I run.py ENGINE CONTAINER < cases.txt > db_ENGINE.txt

ENGINE is mysql, postgres, sqlserver or oracle; CONTAINER a running container
of the image pinned in images.txt (run.sh starts them). Output, one line per
case:

  n <TAB> code points (hex) <TAB> COLUMN:RESULT ...

RESULT is `stored` (the column holds the text unchanged), `kept:K` (it holds
the first K code points: excess trailing blanks were dropped), `null` (it
holds NULL) or `error:CODE` (MySQL errno, PostgreSQL SQLSTATE, SQL Server
error number, Oracle SQLCODE). Only the docker command line and each
database's own client are used.
"""
import subprocess
import sys

COLUMNS = {
    "mysql": [
        ("mysql_utf8mb4", "VARCHAR({n}) CHARACTER SET utf8mb4"),
        ("mysql_utf8mb3", "VARCHAR({n}) CHARACTER SET utf8mb3"),
    ],
    "postgres": [("postgres", "varchar({n})")],
    "sqlserver": [
        ("sqlserver_nvarchar", "nvarchar({n})"),
        ("sqlserver_varchar_utf8", "varchar({n}) COLLATE Latin1_General_100_CI_AS_SC_UTF8"),
    ],
    "oracle": [
        ("oracle_byte", "VARCHAR2({n} BYTE)"),
        ("oracle_char", "VARCHAR2({n} CHAR)"),
        ("oracle_nvarchar2", "NVARCHAR2({n})"),
    ],
}


def text_of(cps):
    return "".join(chr(int(h, 16)) for h in cps.split())


def cps_of(s):
    return " ".join("%04X" % ord(c) for c in s)


def literal(engine, col, s):
    u8 = s.encode("utf-8").hex().upper()
    if engine == "mysql":
        return "CONVERT(UNHEX('%s') USING utf8mb4)" % u8
    if engine == "postgres":
        return "convert_from(decode('%s','hex'),'UTF8')" % u8
    if engine == "sqlserver":
        u16 = s.encode("utf-16-le").hex().upper()
        return "CAST(0x%s AS nvarchar(max))" % u16 if u16 else "N''"
    if engine == "oracle":
        # Used as a PL/SQL initial value (literals up to 32767 bytes there).
        # sqlplus ignores input lines over 4999 characters: split the hex.
        parts = [u8[k : k + 2000] for k in range(0, len(u8), 2000)] or [""]
        v = "UTL_RAW.CAST_TO_VARCHAR2(HEXTORAW(%s))" % " ||\n".join("'%s'" % x for x in parts)
        return "TO_NCHAR(%s)" % v if col == "oracle_nvarchar2" else v
    raise SystemExit("unknown engine " + engine)


def script(engine, cases):
    cols = COLUMNS[engine]
    ns = sorted({n for n, _ in cases})
    tables = [(c, n, "t_%s_%d" % (c, n), ty.format(n=n)) for c, ty in cols for n in ns]
    out = []
    if engine == "mysql":
        out.append("DROP DATABASE IF EXISTS tm; CREATE DATABASE tm; USE tm;")
        out.append("CREATE TABLE err (t VARCHAR(64), id INT, code INT);")
        for _, _, t, ty in tables:
            out.append("CREATE TABLE %s (id INT, v %s);" % (t, ty))
        out.append("DELIMITER //")
        out.append(
            "CREATE PROCEDURE ins(IN tb VARCHAR(64), IN i INT, IN q LONGTEXT) BEGIN "
            "DECLARE CONTINUE HANDLER FOR SQLEXCEPTION BEGIN GET DIAGNOSTICS CONDITION 1 @e = MYSQL_ERRNO; "
            "INSERT INTO err VALUES (tb, i, @e); END; "
            "SET @s = CONCAT('INSERT INTO ', tb, ' VALUES (', i, ', ', q, ')'); "
            "PREPARE st FROM @s; EXECUTE st; DEALLOCATE PREPARE st; END //"
        )
        out.append("DELIMITER ;")
        for i, (n, s) in enumerate(cases):
            for c, cn, t, _ in tables:
                if cn == n:
                    out.append("CALL ins('%s', %d, \"%s\");" % (t, i, literal(engine, c, s)))
        sel = ["SELECT 'R', '%s', id, IFNULL(HEX(v), 'NULL') FROM %s" % (t, t) for _, _, t, _ in tables]
        out.append(" UNION ALL ".join(sel) + " UNION ALL SELECT 'E', t, id, code FROM err;")
    elif engine == "postgres":
        out.append("SET client_min_messages = warning;")
        out.append("DROP SCHEMA IF EXISTS tm CASCADE; CREATE SCHEMA tm; SET search_path = tm;")
        out.append("CREATE TABLE err (t text, id int, code text);")
        for _, _, t, ty in tables:
            out.append("CREATE TABLE %s (id int, v %s);" % (t, ty))
        for i, (n, s) in enumerate(cases):
            for c, cn, t, _ in tables:
                if cn == n:
                    out.append(
                        "DO $$ BEGIN INSERT INTO %s VALUES (%d, %s); EXCEPTION WHEN OTHERS THEN "
                        "INSERT INTO err VALUES ('%s', %d, SQLSTATE); END $$;" % (t, i, literal(engine, c, s), t, i)
                    )
        sel = [
            "SELECT 'R', '%s', id, coalesce(upper(encode(convert_to(v,'UTF8'),'hex')), 'NULL') FROM %s" % (t, t)
            for _, _, t, _ in tables
        ]
        out.append(" UNION ALL ".join(sel) + " UNION ALL SELECT 'E', t, id, code FROM err;")
    elif engine == "sqlserver":
        out.append("SET NOCOUNT ON;")
        out.append("IF DB_ID('tm') IS NOT NULL DROP DATABASE tm;")
        out.append("GO")
        out.append("CREATE DATABASE tm;")
        out.append("GO")
        out.append("USE tm;")
        out.append("CREATE TABLE err (t varchar(64), id int, code int);")
        for _, _, t, ty in tables:
            out.append("CREATE TABLE %s (id int, v %s);" % (t, ty))
        out.append("GO")
        k = 0
        for i, (n, s) in enumerate(cases):
            for c, cn, t, _ in tables:
                if cn == n:
                    out.append(
                        "BEGIN TRY INSERT INTO %s VALUES (%d, %s); END TRY BEGIN CATCH "
                        "INSERT INTO err VALUES ('%s', %d, ERROR_NUMBER()); END CATCH" % (t, i, literal(engine, c, s), t, i)
                    )
                    k += 1
                    if k % 200 == 0:
                        out.append("GO")
        out.append("GO")
        sel = [
            "SELECT 'R', '%s', id, ISNULL(CONVERT(varchar(max), CAST(v AS varbinary(max)), 2), 'NULL') FROM %s" % (t, t)
            for _, _, t, _ in tables
        ]
        out.append(" UNION ALL ".join(sel) + " UNION ALL SELECT 'E', t, id, CAST(code AS varchar(20)) FROM err;")
        out.append("GO")
    elif engine == "oracle":
        out.append("SET FEEDBACK OFF\nSET HEADING OFF\nSET PAGESIZE 0\nSET LINESIZE 32767\nSET TRIMSPOOL ON\nSET TAB OFF\nSET SERVEROUTPUT OFF")
        out.append("WHENEVER SQLERROR EXIT FAILURE")
        out.append(
            "BEGIN FOR r IN (SELECT table_name FROM user_tables WHERE table_name LIKE 'T\\_%' ESCAPE '\\' OR table_name = 'ERR') "
            "LOOP EXECUTE IMMEDIATE 'DROP TABLE ' || r.table_name || ' PURGE'; END LOOP; END;\n/"
        )
        out.append("CREATE TABLE err (t VARCHAR2(64), id NUMBER, code NUMBER);")
        for _, _, t, ty in tables:
            out.append("CREATE TABLE %s (id NUMBER, v %s);" % (t, ty))
        block = []
        for i, (n, s) in enumerate(cases):
            for c, cn, t, _ in tables:
                if cn == n:
                    block.append(
                        "DECLARE c NUMBER; v %s(32767) := %s; BEGIN INSERT INTO %s VALUES (%d, v); EXCEPTION WHEN OTHERS THEN "
                        "c := SQLCODE; INSERT INTO err VALUES ('%s', %d, c); END;"
                        % ("NVARCHAR2" if c == "oracle_nvarchar2" else "VARCHAR2", literal(engine, c, s), t, i, t, i)
                    )
                    if len(block) == 100:
                        out.append("BEGIN\n" + "\n".join(block) + "\nCOMMIT;\nEND;\n/")
                        block = []
        if block:
            out.append("BEGIN\n" + "\n".join(block) + "\nCOMMIT;\nEND;\n/")
        # Read back in PL/SQL: in SQL a RAW stops at 2000 bytes and a VARCHAR2
        # at 4000. SUBSTR counts characters, so no chunk splits one.
        out.append("SET SERVEROUTPUT ON SIZE UNLIMITED FORMAT WRAPPED")
        out.append(
            "DECLARE h VARCHAR2(32767); TYPE rc IS REF CURSOR; cur rc; i NUMBER; v NVARCHAR2(32767); n NUMBER; BEGIN\n"
            "FOR t IN (SELECT table_name FROM user_tables WHERE table_name LIKE 'T\\_%' ESCAPE '\\' ORDER BY table_name) LOOP\n"
            "OPEN cur FOR 'SELECT id, v, NVL2(v, 1, 0) FROM ' || t.table_name;\n"
            "LOOP FETCH cur INTO i, v, n; EXIT WHEN cur%NOTFOUND;\n"
            "IF n = 0 THEN h := 'NULL'; ELSE h := ''; FOR k IN 0 .. CEIL(LENGTH(v) / 500) - 1 LOOP "
            "h := h || RAWTOHEX(UTL_RAW.CAST_TO_RAW(TO_CHAR(SUBSTR(v, k * 500 + 1, 500)))); END LOOP; END IF;\n"
            "DBMS_OUTPUT.PUT_LINE('R' || CHR(9) || LOWER(t.table_name) || CHR(9) || i || CHR(9) || h);\n"
            "END LOOP; CLOSE cur; END LOOP;\n"
            "FOR e IN (SELECT t, id, code FROM err) LOOP DBMS_OUTPUT.PUT_LINE('E' || CHR(9) || e.t || CHR(9) || e.id || CHR(9) || e.code); END LOOP;\n"
            "END;\n/"
        )
        out.append("EXIT")
    return "\n".join(out) + "\n", tables


def run(engine, container, sql):
    if engine == "mysql":
        cmd = ["docker", "exec", "-i", container, "mysql", "-uroot", "-ppw", "--batch", "--skip-column-names", "--raw"]
        p = subprocess.run(cmd, input=sql.encode(), capture_output=True)
    elif engine == "postgres":
        cmd = ["docker", "exec", "-i", container, "psql", "-U", "postgres", "-q", "-At", "-F", "\t", "-v", "ON_ERROR_STOP=1", "-f", "-"]
        p = subprocess.run(cmd, input=sql.encode(), capture_output=True)
    elif engine == "sqlserver":
        subprocess.run(["docker", "exec", "-i", container, "sh", "-c", "cat > /tmp/tm.sql"], input=sql.encode(), check=True)
        cmd = ["docker", "exec", container, "/opt/mssql-tools18/bin/sqlcmd", "-C", "-S", "localhost", "-U", "sa",
               "-P", "Pw12345!Strong", "-b", "-h", "-1", "-y", "8000", "-s", "\t", "-i", "/tmp/tm.sql"]
        p = subprocess.run(cmd, capture_output=True)
    else:
        subprocess.run(["docker", "exec", "-i", container, "sh", "-c", "cat > /tmp/tm.sql"], input=sql.encode(), check=True)
        cmd = ["docker", "exec", container, "sh", "-c", "NLS_LANG=AMERICAN_AMERICA.AL32UTF8 sqlplus -s system/pw@localhost/FREEPDB1 @/tmp/tm.sql"]
        p = subprocess.run(cmd, capture_output=True)
    if p.returncode != 0:
        sys.stderr.write(p.stdout.decode(errors="replace")[-3000:] + p.stderr.decode(errors="replace")[-3000:])
        raise SystemExit("run.py: %s client failed (exit %d)" % (engine, p.returncode))
    return p.stdout.decode()


def decode_stored(engine, col, hexs):
    if hexs == "NULL":
        return None
    b = bytes.fromhex(hexs)
    if engine == "sqlserver" and col == "sqlserver_nvarchar":
        return b.decode("utf-16-le")
    return b.decode("utf-8")


def main():
    engine, container = sys.argv[1], sys.argv[2]
    cases = []
    for line in sys.stdin:
        line = line.rstrip("\n")
        if not line:
            continue
        n, cps = line.split("\t")
        cases.append((int(n), text_of(cps)))
    sql, tables = script(engine, cases)
    raw = run(engine, container, sql)
    col_of = {t: c for c, _, t, _ in tables}
    res = {}
    for line in raw.splitlines():
        f = [x.strip() for x in line.split("\t")]
        if len(f) != 4 or f[0] not in ("R", "E"):
            continue
        t, i = f[1].lower(), int(f[2])
        col = col_of[t]
        if f[0] == "E":
            res[(col, i)] = "error %s" % f[3]
        else:
            v = decode_stored(engine, col, f[3])
            s = cases[i][1]
            if v is None:
                res[(col, i)] = "null"
            elif v == s:
                res[(col, i)] = "stored"
            elif s.startswith(v):
                res[(col, i)] = "kept:%d" % len(v)
            else:
                raise SystemExit("run.py: %s case %d holds something that is not a prefix of the text" % (col, i))
    out = []
    for i, (n, s) in enumerate(cases):
        cols = []
        for c, _ in COLUMNS[engine]:
            if (c, i) not in res:
                raise SystemExit("run.py: no result for %s case %d" % (c, i))
            cols.append("%s:%s" % (c, res[(c, i)].replace(" ", ":")))
        out.append("%d\t%s\t%s\n" % (n, cps_of(s), " ".join(cols)))
    sys.stdout.write("".join(out))


main()
