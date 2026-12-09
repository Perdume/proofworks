# Python float() over cases.txt -> o_py.txt. Run with: python3 -I py_probe.py
import os
HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "cases.txt"), encoding="utf-8") as f:
    cases = f.read().split("\n")[:-1]
with open(os.path.join(HERE, "o_py.txt"), "w", encoding="utf-8") as out:
    for l in cases:
        try:
            r = repr(float(l))
        except ValueError:
            r = "ERR"
        out.write("PY\t%r\t%s\n" % (l, r))
