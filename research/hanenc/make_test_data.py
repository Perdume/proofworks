#!/usr/bin/env python3
"""Write crates/hanenc/tests/data/NormalizationTest-17.0.0-no-part1.txt from the pinned file.

Usage: make_test_data.py DATA_DIR OUT_DIR

Every part except Part 1 (per-character cases, which tests/tables.rs covers for every scalar
value against ICU), without comments. `make verify-full` also runs the whole original file.
"""
import os
import sys

data, out_dir = sys.argv[1], sys.argv[2]
src = os.path.join(data, "NormalizationTest.txt")
lines = ["# NormalizationTest-17.0.0.txt (https://www.unicode.org/Public/17.0.0/ucd/, sha256 5019ffd5...)",
         "# without @Part1 and without comments. Part 1 is covered by tests/tables.rs (every scalar value",
         "# against ICU); `make verify-full` runs the whole original file. Unicode License v3."]
part = None
n = 0
for line in open(src, encoding="utf-8"):
    if line.startswith("@Part"):
        part = line.split()[0]
        lines.append(part)
        continue
    if line.startswith("#") or not line.strip() or part == "@Part1":
        continue
    lines.append(line.split("#")[0].strip())
    n += 1
open(os.path.join(out_dir, "NormalizationTest-17.0.0-no-part1.txt"), "w").write("\n".join(lines) + "\n")
print(f"NormalizationTest without Part 1: {n} lines")
