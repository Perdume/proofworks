#!/usr/bin/env python3
"""Python validators vs what glibc getaddrinfo dials, over the ipresolve corpus.

Reads crates/ipresolve/tests/corpus/glibc.tsv (hex input, 10 oracle columns)
and prints one JSON line per input: python ipaddress verdicts for each input.
"""
import ipaddress
import json
import sys

for line in open(sys.argv[1], encoding="utf-8"):
    cols = line.rstrip("\n").split("\t")
    raw = bytes.fromhex(cols[0])
    try:
        s = raw.decode("utf-8")
    except UnicodeDecodeError:
        s = None
    r = {"hex": cols[0]}
    try:
        a = ipaddress.ip_address(s)
        r["py"] = str(a)
        r["py_private"] = a.is_private
        r["py_loopback"] = a.is_loopback
        r["py_global"] = a.is_global
    except Exception:
        r["py"] = None
    print(json.dumps(r))
