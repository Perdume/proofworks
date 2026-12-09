# Python bytes.fromhex over cases.txt -> o_py.txt. Run with: python3 -I py_probe.py
# (cases.txt spells a tab as the two characters \t, like gp.go)
import os
HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "cases.txt"), encoding="utf-8") as f:
    cases = [l.replace("\\t", "\t") for l in f.read().split("\n")[:-1]]
with open(os.path.join(HERE, "o_py.txt"), "w", encoding="utf-8") as out:
    for l in cases:
        try:
            r = bytes.fromhex(l).hex()
        except ValueError:
            r = "ERR"
        out.write("PY\t%r\t%s\n" % (l, r))
