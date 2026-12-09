#!/usr/bin/env python3
"""Resolve every case in cases.jsonl with this interpreter's
urllib.parse.urljoin and write py.jsonl: {"ok": result} or
{"err": "base:<kind>" | "ref:<kind>"}. Run with: python3 -I oracle_py.py [DIR]   (DIR holds cases.jsonl; default here)
"""
import json
import os
import platform
import sys
from urllib.parse import urljoin, urlparse

HERE = os.path.dirname(os.path.abspath(__file__))


def kind(e):
    m = str(e)
    if m == "Invalid IPv6 URL":
        return "invalid_ipv6_url"
    if "NFKC" in m:
        return "nfkc_netloc"
    if ("IPvFuture" in m or "cannot be in brackets" in m
            or "does not appear to be an IPv4 or IPv6 address" in m):
        return "bracketed_host"
    return "other:" + m


def main():
    d = sys.argv[1] if len(sys.argv) > 1 else HERE
    out = []
    with open(os.path.join(d, "cases.jsonl"), encoding="utf-8") as f:
        for line in f:
            b, r = json.loads(line)
            try:
                out.append({"ok": urljoin(b, r)})
            except ValueError as e:
                try:
                    urlparse(b)
                    which = "ref"
                except ValueError:
                    which = "base"
                out.append({"err": which + ":" + kind(e)})
    with open(os.path.join(d, "py.jsonl"), "w", encoding="utf-8") as f:
        for o in out:
            f.write(json.dumps(o, ensure_ascii=True) + "\n")
    print(f"CPython {platform.python_version()}: {len(out)} urljoin results")


if __name__ == "__main__":
    main()
