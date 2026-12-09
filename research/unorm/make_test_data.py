#!/usr/bin/env python3
"""Writes crates/unorm/tests/data/NormalizationTest.txt from the pinned upstream file.

usage: make_test_data.py DATA_DIR OUT_DIR

The copy is NormalizationTest.txt (18.0.0) with comments removed (the
character names make up most of the file). Every test line is kept, in order,
with the @Part headers. The script also checks that every test line of
NormalizationTest-17.0.0.txt is present in the 18.0.0 file, so passing the
committed copy means passing the 17.0.0 file as well.
"""
import os
import sys


def tests(path):
    out = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if line.startswith("#") or not line.strip():
                continue
            out.append(line.split("#", 1)[0].rstrip())
    return out


def main(data_dir, out_dir):
    cur = tests(os.path.join(data_dir, "NormalizationTest.txt"))
    old = tests(os.path.join(data_dir, "NormalizationTest-17.0.0.txt"))
    have = set(cur)
    missing = [l for l in old if l not in have]
    if missing:
        sys.exit(f"make_test_data: {len(missing)} lines of 17.0.0 are not in 18.0.0, e.g. {missing[0]}")
    with open(os.path.join(data_dir, "NormalizationTest.txt"), encoding="utf-8") as f:
        first = f.readline().strip()
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, "NormalizationTest.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(f"{first} with comments removed by research/unorm/make_test_data.py.\n")
        f.write(f"# Every test line of NormalizationTest-17.0.0.txt ({len(set(l for l in old if not l.startswith('@')))} distinct) is also here.\n")
        for l in cur:
            f.write(l + "\n")
    n = sum(1 for l in cur if not l.startswith("@"))
    print(f"make_test_data: {n} test lines (18.0.0), 17.0.0 is a subset")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
