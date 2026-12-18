#!/usr/bin/env python3
"""Check that the arrays copied into lean/Locarr/Arrays.lean equal the crate's certificates.

Each `def <name> : List (List Nat) := [...]` in Arrays.lean is preceded by a docstring naming
its source file under crates/locarr/; this script parses both and compares the rows.

  python3 lean/scripts/locarr_arrays.py --check   exit 1 if a copy differs from its source
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
LEAN = ROOT / "lean" / "Locarr" / "Arrays.lean"
DEF = re.compile(r"/-- `(crates/locarr/[^`]+)`.*?-/\s*def (\w+) : List \(List Nat\) := \[(.*?)\]\n\n", re.S)


def la_rows(path):
    rows = []
    for line in path.read_text().splitlines():
        if not line.strip() or line.startswith("#") or line.startswith("la ") or line.startswith("levels"):
            continue
        rows.append([int(x) for x in line.split()])
    return rows


def main():
    text = LEAN.read_text()
    found = DEF.findall(text)
    if not found:
        sys.exit("locarr_arrays: no array definitions found in " + str(LEAN))
    bad = 0
    for src, name, body in found:
        lean_rows = [[int(x) for x in re.findall(r"\d+", r)] for r in re.findall(r"\[([^\[\]]*)\]", body)]
        if lean_rows != la_rows(ROOT / src):
            print(f"locarr_arrays: {name} differs from {src}")
            bad += 1
    if bad:
        sys.exit(1)
    print(f"locarr_arrays: {len(found)} array(s) match their certificates")


if __name__ == "__main__":
    main()
