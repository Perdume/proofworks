#!/usr/bin/env python3
"""Real CPython urllib.parse over the differential inputs.
Output per input: hostname <TAB> port   (\\E = raises, \\N = None)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from esc import esc, read_inputs
from urllib.parse import urlsplit

assert sys.version_info[:3] == (3, 13, 18), sys.version
out = open(sys.argv[2], "w", encoding="utf-8")
out.write("# CPython %s urllib.parse.urlsplit(input).hostname / .port\n" % sys.version.split()[0])
for s in read_inputs(sys.argv[1]):
    try:
        u = urlsplit(s)
    except ValueError:
        out.write("\\E\t\\E\n")
        continue
    h = esc(u.hostname)
    try:
        p = u.port
        p = "\\N" if p is None else str(p)
    except ValueError:
        p = "\\E"
    out.write(h + "\t" + p + "\n")
