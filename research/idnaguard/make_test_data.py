#!/usr/bin/env python3
"""Derive crates/idnaguard/tests/data/* from the pinned upstream files.

Usage: make_test_data.py DATA_DIR OUT_DIR

  IdnaTestV2.txt              copied unchanged
  IdnaMappingTable.txt        comments removed (header kept)
  Idna2008.txt                comments removed (header and @missing kept)
  NormalizationTest-nfc.txt   NormalizationTest.txt with the five columns
                              written as UTF-8 instead of hex, comments removed
  wpt_IdnaTestV2.tsv          web-platform-tests url/resources/IdnaTestV2.json as
                              `input<TAB>output` (output `!FAIL` for null);
                              backslash, tab and control characters escaped as \\u{X}
"""
import json
import os
import shutil
import sys


def strip(src, dst, keep_header=5):
    out = []
    for i, line in enumerate(open(src, encoding="utf-8").read().split("\n")):
        if i < keep_header or line.startswith("# @missing"):
            out.append(line)
            continue
        d = line.split("#", 1)[0].rstrip()
        if d:
            out.append(d)
    open(dst, "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")


def esc(s):
    o = []
    for c in s:
        if c in "\\\t;" or ord(c) < 0x20 or 0x7F <= ord(c) < 0xA0:
            o.append("\\u{%X}" % ord(c))
        else:
            o.append(c)
    return "".join(o)


def main():
    data, out = sys.argv[1], sys.argv[2]
    shutil.copyfile(os.path.join(data, "IdnaTestV2.txt"), os.path.join(out, "IdnaTestV2.txt"))
    strip(os.path.join(data, "IdnaMappingTable.txt"), os.path.join(out, "IdnaMappingTable.txt"))
    strip(os.path.join(data, "Idna2008.txt"), os.path.join(out, "Idna2008.txt"))
    lines = ["# NormalizationTest.txt (Unicode 18.0.0), columns as UTF-8; see research/idnaguard/make_test_data.py"]
    for line in open(os.path.join(data, "NormalizationTest.txt"), encoding="utf-8"):
        d = line.split("#", 1)[0].strip()
        if not d or d.startswith("@"):
            continue
        cols = [c.strip() for c in d.split(";")[:5]]
        lines.append(";".join(esc("".join(chr(int(x, 16)) for x in c.split())) for c in cols))
    open(os.path.join(out, "NormalizationTest-nfc.txt"), "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
    tests = json.load(open(os.path.join(data, "wpt_IdnaTestV2.json"), encoding="utf-8"))
    rows = ["# web-platform-tests url/resources/IdnaTestV2.json as input<TAB>output (!FAIL = failure)"]
    for t in tests:
        if not isinstance(t, dict):
            continue
        if any(0xD800 <= ord(c) < 0xE000 for c in t["input"]):
            continue  # lone surrogates cannot be a Rust &str
        rows.append(esc(t["input"]) + "\t" + ("!FAIL" if t["output"] is None else esc(t["output"])))
    open(os.path.join(out, "wpt_IdnaTestV2.tsv"), "w", encoding="utf-8", newline="\n").write("\n".join(rows) + "\n")
    print(f"test data written to {out}")


if __name__ == "__main__":
    main()
