#!/usr/bin/env python3
"""gix-config-value's Color against gitconfig::color::parse (git 2.46+).

usage: gix_diff.py HARNESS
Feeds every value of up to three words over a vocabulary (the oracle's
plus the corners below) and every value of up to four bytes over the
characters that matter, prints the divergences by class.
"""
import collections, itertools, re, subprocess, sys

WORDS = [b"red", b"RED", b"brightblue", b"Bright", b"default", b"normal", b"reset",
         b"bold", b"Bold", b"no-bold", b"nodim", b"no", b"strike", b"-1", b"-2", b"7",
         b"15", b"16", b"255", b"256", b"+3", b"#ff8000", b"#f80", b"x", b"bright7",
         b"-0", b"007", b"red\x0cbold", b"red\x0bbold", "red bold".encode(),
         b"red\x00bold", b"NOBOLD", b"noreset", b"no-reset", b"Reset", b"DEFAULT"]
BYTES = b"019-+#af \t\x0b"

def values():
    out = set()
    for n in range(4):
        for t in itertools.product(WORDS, repeat=n):
            out.add(b" ".join(t))
    for n in range(5):
        for t in itertools.product(BYTES, repeat=n):
            out.add(bytes(t))
    return sorted(out)

def tag(v):
    t = []
    for name, pat in [("VT", b"\x0b"), ("FF", b"\x0c"), ("NBSP", b"\xc2\xa0"), ("NUL", b"\x00")]:
        if pat in v:
            t.append(name)
    if re.search(rb"(^|\s)-0+(\s|$)", v):
        t.append("-0")
    if re.search(rb"(^|\s)-0+1(\s|$)", v):
        t.append("-01")
    return "+".join(t) or "other"

def main():
    vals = values()
    inp = "".join(v.hex() + "\n" for v in vals)
    out = subprocess.run([sys.argv[1]], input=inp.encode(), capture_output=True, check=True).stdout
    cls, ex, same = collections.Counter(), {}, 0
    for line in out.decode().splitlines():
        h, a, b = line.split("\t")
        if a == b:
            same += 1
            continue
        v = bytes.fromhex(h)
        k = ("git ok" if a != "err" else "git err", "gix ok" if b != "err" else "gix err", tag(v))
        cls[k] += 1
        ex.setdefault(k, []).append((v, a, b))
    print(f"{len(vals)} values, {same} read alike, {len(vals) - same} differently")
    for k, n in cls.most_common():
        print(f"{n:6} {k[0]:7} {k[1]:7} {k[2]}")
        v, a, b = min(ex[k], key=lambda e: (len(e[0]), e[0]))
        print(f"         e.g. {v!r}: git {a} / gix {b}")

main()
