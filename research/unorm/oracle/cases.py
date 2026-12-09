#!/usr/bin/env python3
"""Writes crates/unorm/tests/data/oracle-cases.txt, the inputs of the recorded Node and Python oracles.

usage: cases.py DATA_DIR > ../../../crates/unorm/tests/data/oracle-cases.txt   (DATA_DIR from ../fetch.sh)

One input per line, as space-separated hex code points. The selection comes
from the UCD files only (not from unorm), deterministically:
  1. every code point with a nonzero combining class, a decomposition mapping,
     or a quick check value other than Yes in any form (Unicode 18.0.0);
  2. all Hangul jamo (conjoining and compatibility) and every 37th syllable;
  3. hand-written cases (macOS file names, jamo that do and do not compose,
     mark reordering, chained composites, singletons);
  4. 6,000 seeded random strings over those code points.
"""
import os
import random
import sys


def data_lines(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if line:
                yield [x.strip() for x in line.split(";")]


def cp_range(field):
    if ".." in field:
        a, b = field.split("..")
        return range(int(a, 16), int(b, 16) + 1)
    return range(int(field, 16), int(field, 16) + 1)


def main(data_dir):
    interesting = set()
    for f in data_lines(os.path.join(data_dir, "UnicodeData.txt")):
        cp = int(f[0], 16)
        if f[1].endswith("First>") or f[1].endswith("Last>"):
            continue
        if f[3] != "0" or f[5]:
            interesting.add(cp)
    for f in data_lines(os.path.join(data_dir, "DerivedNormalizationProps.txt")):
        if f[1] in ("NFD_QC", "NFC_QC", "NFKD_QC", "NFKC_QC"):
            interesting.update(cp_range(f[0]))
    hangul = list(range(0x1100, 0x1200)) + list(range(0xA960, 0xA980)) + list(range(0xD7B0, 0xD800)) \
        + list(range(0x3131, 0x318F)) + list(range(0xAC00, 0xD7A4, 37))
    singles = sorted(interesting | set(hangul))
    hand = [
        "1112 1161 11AB 1100 1173 11AF 002E 0074 0078 0074",  # 한글.txt as macOS writes it
        "D55C AE00 002E 0074 0078 0074",
        "1112 1161",            # L V -> LV
        "D55C 11AB",            # LVT + T: no composition
        "1100 1100 1161",       # L L V
        "314E 314F 3134",       # compatibility jamo (NFKC -> conjoining, then composes)
        "3131 314F",
        "1100 0301 1161",       # a mark between L and V blocks the syllable
        "0041 030A", "212B", "00C5", "0041 0301 0323", "0041 0323 0301",
        "0061 0316 0301", "0061 0315 0301 0316", "1E9B 0323", "0344", "0F73", "0F77",
        "113C2 113C5", "113C2 113C2 113C2", "1611E 16123", "1611E 1611E 1611F", "16D67 16D68",
        "321C 0041", "FF21 FF22", "FB01", "2460", "33CF", "2126", "1E0B 0323", "0063 0327 0301",
        "0627 0653", "0B47 0B3E", "0B47 0300 0B3E", "0915 093C", "0958", "2ADC", "FA2D",
    ]
    rng = random.Random(20261209)
    pool = singles
    starters = [0x61, 0x65, 0x41, 0x6F, 0x75, 0x1100, 0x1112, 0x11A8, 0x0B47, 0x113C2, 0x1611E, 0x16D67]
    rand = []
    for _ in range(6000):
        n = rng.randint(1, 6)
        s = []
        for _ in range(n):
            r = rng.random()
            if r < 0.15:
                s.append(rng.choice(starters))
            elif r < 0.25:
                s.append(rng.randrange(0xAC00, 0xD7A4))
            elif r < 0.30:
                s.append(rng.randrange(0x1100, 0x1200))
            else:
                s.append(rng.choice(pool))
        rand.append(" ".join(f"{c:04X}" for c in s))
    out = sys.stdout
    for c in singles:
        out.write(f"{c:04X}\n")
    for h in hand:
        out.write(h + "\n")
    for r in rand:
        out.write(r + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
