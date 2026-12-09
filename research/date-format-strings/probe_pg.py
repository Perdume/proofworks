#!/usr/bin/env python3
"""Write the SQL that renders every pg case of cases.tsv with PostgreSQL
to_char(timestamptz, text) at every instant of instants.txt, in UTC and
Asia/Seoul. psql -At -F TAB prints dialect, zone, instant, pattern, output.

    python3 probe_pg.py DIR > probe.sql
"""
import os
import sys

d = sys.argv[1]


def rows(name):
    with open(os.path.join(d, name), encoding="utf-8") as f:
        return [l.rstrip("\n") for l in f if l.strip() and not l.startswith("#")]


def q(s):
    return "'" + s.replace("'", "''") + "'"


pats = [l.split("\t")[1] for l in rows("cases.tsv") if l.split("\t")[0] == "pg"]
for zone in ("UTC", "Asia/Seoul"):
    print(f"SET TIME ZONE {q(zone)};")
    for p in pats:
        for t in rows("instants.txt"):
            print(f"SELECT 'pg', {q(zone)}, {q(t)}, {q(p)}, to_char({q(t)}::timestamptz, {q(p)});")
