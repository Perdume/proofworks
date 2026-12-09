# Python int(s) / int(s, 0) over cases.txt -> o_py.txt. Run with: python3 -I py_probe.py
import os
HERE = os.path.dirname(os.path.abspath(__file__))


def show(f):
    try:
        return str(f())
    except ValueError:
        return "ERR"


with open(os.path.join(HERE, "cases.txt"), encoding="utf-8") as f:
    cases = f.read().split("\n")[:-1]
with open(os.path.join(HERE, "o_py.txt"), "w", encoding="utf-8") as out:
    for l in cases:
        out.write("PY\t%r\tint=%s\tint0=%s\n" % (l, show(lambda: int(l)), show(lambda: int(l, 0))))
