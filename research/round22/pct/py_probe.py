# Python urllib.parse.unquote over cases.txt -> o_py.txt. Run with: python3 -I py_probe.py
import os
from urllib.parse import unquote
HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "cases.txt"), encoding="utf-8") as f:
    cases = f.read().split("\n")[:-1]
with open(os.path.join(HERE, "o_py.txt"), "w", encoding="utf-8") as out:
    for l in cases:
        out.write("PY\tunquote=%r \tinput=%r\n" % (unquote(l), l))
