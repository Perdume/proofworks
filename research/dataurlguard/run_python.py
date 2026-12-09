#!/usr/bin/env python3
"""Oracle: CPython urllib.request (DataHandler, RFC 2397) on every corpus input.

Output: JSON array, one result per line:
  [1, get_content_type(), body_hex, raw Content-Type header]  or  [0, error_name]
"""
import json
import sys
import urllib.request

corpus = json.load(open(sys.argv[1]))
opener = urllib.request.build_opener()
out = []
for inp in corpus:
    try:
        r = opener.open(inp, timeout=5)
        body = r.read()
        out.append([1, r.headers.get_content_type(), body.hex(), r.headers.get("Content-Type")])
    except Exception as e:  # noqa: BLE001 - every failure is a result
        out.append([0, type(e).__name__])
sys.stdout.write("[\n" + ",\n".join(json.dumps(x, ensure_ascii=True) for x in out) + "\n]\n")
