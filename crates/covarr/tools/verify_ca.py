#!/usr/bin/env python3
"""Independent covering-array certificate checker (Python 3, no dependencies).

Shares no code with the Rust crate. For every t-subset of columns it collects
the distinct symbol tuples that appear (via zip/set) and compares their number
with the product of the column alphabets.

usage: verify_ca.py FILE.ca [FILE.ca ...]   exit 0 iff every file verifies
"""
import itertools
import sys
import time


def parse(path):
    rows, header = [], None
    with open(path) as f:
        for raw in f:
            line = raw.split("#", 1)[0].strip()
            if not line:
                continue
            if header is None:
                tok = line.split()
                if tok[0] != "ca":
                    raise ValueError("header must start with 'ca'")
                n, t = int(tok[1]), int(tok[2])
                if tok[3] == "levels":
                    levels = [int(x) for x in tok[4:]]
                else:
                    levels = [int(tok[4])] * int(tok[3])
                header = (n, t, levels)
                continue
            k = len(header[2])
            if " " not in line and "\t" not in line and len(line) == k and line.isdigit():
                row = [int(ch) for ch in line]
            else:
                row = [int(x) for x in line.split()]
            if len(row) != k:
                raise ValueError("row %d has %d symbols, expected %d" % (len(rows) + 1, len(row), k))
            for c, x in enumerate(row):
                if not 0 <= x < header[2][c]:
                    raise ValueError("row %d column %d: symbol %d out of range" % (len(rows) + 1, c, x))
            rows.append(row)
    if header is None:
        raise ValueError("empty file")
    n, t, levels = header
    if len(rows) != n:
        raise ValueError("header says %d rows, found %d" % (n, len(rows)))
    return n, t, levels, rows


def missing(t, levels, rows):
    k = len(levels)
    cols = [tuple(r[c] for r in rows) for c in range(k)]
    miss = 0
    first = None
    for s in itertools.combinations(range(k), t):
        need = 1
        for c in s:
            need *= levels[c]
        got = len(set(zip(*(cols[c] for c in s))))
        if got < need:
            miss += need - got
            if first is None:
                first = s
    return miss, first


def main(paths):
    ok = True
    for p in paths:
        t0 = time.time()
        try:
            n, t, levels, rows = parse(p)
            miss, first = missing(t, levels, rows)
        except (ValueError, OSError) as e:
            print("FAIL %s: %s" % (p, e))
            ok = False
            continue
        v = levels[0] if len(set(levels)) == 1 else "mixed"
        shape = "CA(%d;%d,%d,%s)" % (n, t, len(levels), v)
        if miss == 0:
            print("OK   %s %s %.2fs" % (p, shape, time.time() - t0))
        else:
            print("FAIL %s %s: %d tuples missing, first on columns %s" % (p, shape, miss, first))
            ok = False
    return 0 if ok else 1


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    sys.exit(main(sys.argv[1:]))
