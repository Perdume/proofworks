"""Independent check of every witness file (pure Python, no Rust code shared).

    python3 -I verify_witnesses.py [witnesses/*.txt]

For each exps= line: the polynomial sum of x^e is divided by the generator
x^width + poly with Python integers (gf2.mod; above 2^20 bits, the sum of
x^e mod g by square-and-multiply) and must leave remainder 0; the
number of terms must equal weight= and the span (max - min) must equal
degree=. Prints one line per file; exit 1 if anything fails. Takes well under
a second for all files.
"""
import glob
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402


def check(path):
    hdr = {}
    rows = []
    for line in open(path):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        if line.startswith("exps="):
            rows.append([int(x) for x in line[5:].split(",")])
        else:
            for kv in line.split():
                k, v = kv.split("=", 1)
                hdr[k] = v
    width = int(hdr["width"])
    g = (1 << width) | int(hdr["poly"], 16)
    if not rows:
        return "no exps= line"
    for ex in rows:
        if len(set(ex)) != len(ex):
            return f"repeated exponent in {ex}"
        if max(ex) < 1 << 20:  # short: divide the whole polynomial
            e = 0
            for x in ex:
                e ^= 1 << x
            r = gf2.mod(e, g)
        else:  # long: sum of x^e mod g, each by square-and-multiply
            r = 0
            for x in ex:
                r ^= gf2.xpow(x, g)
        if r != 0:
            return f"not a multiple: {ex}"
        if "weight" in hdr and len(ex) != int(hdr["weight"]):
            return f"{len(ex)} terms, header weight {hdr['weight']}"
        if "degree" in hdr and max(ex) - min(ex) != int(hdr["degree"]):
            return f"span {max(ex) - min(ex)}, header degree {hdr['degree']}"
    return None


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    files = sys.argv[1:] or sorted(glob.glob(os.path.join(here, "witnesses", "*.txt")))
    bad = 0
    for f in files:
        err = check(f)
        name = os.path.relpath(f, here)
        if err:
            bad += 1
            print(f"FAIL {name}: {err}")
        else:
            print(f"ok   {name}")
    print(f"{len(files) - bad}/{len(files)} witness files check (Python gf2, independent of the Rust search)")
    sys.exit(1 if bad else 0)


main()
