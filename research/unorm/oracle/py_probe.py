"""CPython unicodedata.normalize over crates/unorm/tests/data/oracle-cases.txt.

usage: python3 -I py_probe.py > ../../../crates/unorm/tests/data/oracle-python.txt
Same line format as node_probe.js (empty = unchanged, "c" = same as NFC,
"d" = same as NFD, "k" = NFKD same as NFKC); "assigned" means unicodedata.category is
not Cn in this Python's Unicode version.
"""
import os
import sys
import unicodedata

here = os.path.dirname(os.path.abspath(__file__))


def hexs(s):
    return " ".join(f"{ord(c):04X}" for c in s)


out = [f"# unicodedata.normalize, Unicode {unicodedata.unidata_version}"]
with open(os.path.join(here, "../../../crates/unorm/tests/data/oracle-cases.txt"), encoding="ascii") as f:
    for line in f:
        line = line.strip()
        if not line:
            continue
        s = "".join(chr(int(h, 16)) for h in line.split())
        assigned = all(unicodedata.category(c) != "Cn" for c in s)
        n = [unicodedata.normalize(form, s) for form in ("NFC", "NFD", "NFKC", "NFKD")]
        fields = []
        for i, x in enumerate(n):
            if x == s:
                fields.append("")
            elif i == 2 and x == n[0]:
                fields.append("c")
            elif i == 3 and x == n[1]:
                fields.append("d")
            elif i == 3 and x == n[2]:
                fields.append("k")
            else:
                fields.append(hexs(x))
        out.append(("A" if assigned else "U") + ";" + ";".join(fields))
sys.stdout.write("\n".join(out) + "\n")
