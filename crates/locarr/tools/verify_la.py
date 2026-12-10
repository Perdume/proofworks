#!/usr/bin/env python3
"""Independent checker for locating arrays (pure Python, no dependencies).

File format (shared with the Rust crate):
    # comments
    la N k d t bar        header: N rows, k columns, (d, t) or (dbar, t) when the last word is "bar"
    levels v1 v2 ... vk   optional; default 2 for every column unless the header has "v=V"
    then N lines of k integers separated by spaces.

Checks:
  * covering (only for dbar): every t-way interaction appears in some row,
  * locating: for all distinct sets T1, T2 of t-way interactions with |T1| = |T2| = d
    (or |T1|, |T2| <= d for dbar), rho(T1) != rho(T2).

d is limited to 1 and 2 here (enumerating d-sets is the bottleneck for larger d).

usage: verify_la.py FILE...      exit 0 if every file passes
       verify_la.py --sat k N model.out   decode a SAT model of research/locarr/encode_la.py
                                          (x[r][c] = 1 + r*k + c) and check it

This file does not import anything from the locarr crate; it re-derives every row set
from the definition so that it can serve as the second, independent checker.
"""
import itertools
import sys


def interactions(levels, t):
    k = len(levels)
    for cols in itertools.combinations(range(k), t):
        for vals in itertools.product(*[range(levels[c]) for c in cols]):
            yield tuple(zip(cols, vals))


def rho(rows, inter):
    m = 0
    for i, row in enumerate(rows):
        if all(row[c] == v for c, v in inter):
            m |= 1 << i
    return m


def check(rows, levels, d, t, bar):
    """Return None if (d,t)/(dbar,t)-locating, else a string describing a violation."""
    ints = list(interactions(levels, t))
    masks = [rho(rows, I) for I in ints]
    if bar:
        for I, m in zip(ints, masks):
            if m == 0:
                return f"interaction {I} is not covered"
    if d == 1:
        seen = {}
        for I, m in zip(ints, masks):
            if m in seen:
                return f"rho{I} == rho{seen[m]}"
            seen[m] = I
        return None
    if d == 2:
        # sets of size exactly 2 (and, for bar, also size 1 and 0)
        seen = {}
        if bar:
            seen[0] = ()
            for I, m in zip(ints, masks):
                if m in seen:
                    return f"rho{{{I}}} == rho{seen[m]}"
                seen[m] = (I,)
        for (i, mi), (j, mj) in itertools.combinations(enumerate(masks), 2):
            m = mi | mj
            key = (ints[i], ints[j])
            if m in seen:
                # equal unions are allowed only for the very same set
                prev = seen[m]
                if set(prev) != set(key):
                    return f"rho{key} == rho{prev}"
            else:
                seen[m] = key
        if not bar:
            return None
        return None
    raise ValueError("d must be 1 or 2")


def parse(path):
    rows, levels, hdr = [], None, None
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            w = line.split()
            if w[0] == "la":
                hdr = w
                continue
            if w[0] == "levels":
                levels = [int(z) for z in w[1:]]
                continue
            if w[0] == "names":
                continue
            rows.append([int(z) for z in w])
    if hdr is None:
        raise ValueError(f"{path}: no 'la' header")
    N, k, d, t = map(int, hdr[1:5])
    bar = "bar" in hdr[5:]
    v = 2
    for z in hdr[5:]:
        if z.startswith("v="):
            v = int(z[2:])
    if levels is None:
        levels = [v] * k
    if len(rows) != N or any(len(r) != k for r in rows) or len(levels) != k:
        raise ValueError(f"{path}: shape does not match header")
    for r in rows:
        for c, x in enumerate(r):
            if not 0 <= x < levels[c]:
                raise ValueError(f"{path}: symbol {x} out of range in column {c}")
    return rows, levels, d, t, bar


def main(argv):
    if len(argv) >= 1 and argv[0] == "--sat":
        k, N, path = int(argv[1]), int(argv[2]), argv[3]
        vals = set()
        for line in open(path):
            if line.startswith("v "):
                vals.update(int(z) for z in line.split()[1:])
        rows = [[1 if (1 + r * k + c) in vals else 0 for c in range(k)] for r in range(N)]
        err = check(rows, [2] * k, 1, 2, True)
        print(f"la {N} {k} 1 2 bar")
        for r in rows:
            print(" ".join(map(str, r)))
        if err:
            print("# FAIL", err, file=sys.stderr)
            return 1
        print(f"# decoded model passes (1bar,2) check", file=sys.stderr)
        return 0
    bad = 0
    for p in argv:
        try:
            rows, levels, d, t, bar = parse(p)
            err = check(rows, levels, d, t, bar)
        except ValueError as ex:
            err = str(ex)
        if err:
            print(f"FAIL {p}: {err}")
            bad += 1
        else:
            print(f"ok   {p}: ({d}{'bar' if bar else ''},{t})-LA with {len(rows)} rows, {len(levels)} columns, levels {levels}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
