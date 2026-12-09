#!/usr/bin/env python3
"""Extract Go's pow10Tab (src/internal/strconv/pow10tab.go) into a plain table.

usage: extract_pow10tab.py GOROOT OUT

OUT gets one line per power of ten, "p hi lo" (hex, no 0x), preceded by a
header naming the source file and its SHA-256. The Rust model and the Python
checker read OUT; the certificate re-derives every entry from the definition
(pm = ceil(10^p * 2^(127 - floor(log2 10^p))), stored as hi*2^64 - lo), so the
file is an input being checked, not a trusted constant.
"""
import hashlib
import re
import sys


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    goroot, out = sys.argv[1], sys.argv[2]
    path = goroot.rstrip("/") + "/src/internal/strconv/pow10tab.go"
    raw = open(path, "rb").read()
    src = raw.decode()
    version = open(goroot.rstrip("/") + "/VERSION").read().split()[0]
    lo_p = int(re.search(r"pow10Min = (-?\d+)", src).group(1))
    hi_p = int(re.search(r"pow10Max = (-?\d+)", src).group(1))
    rows = re.findall(r"\{0x([0-9a-f]{16}), 0x([0-9a-f]{16})\}, // 1e(-?\d+) \* 2\*\*(-?\d+)", src)
    if len(rows) != hi_p - lo_p + 1:
        sys.exit(f"expected {hi_p - lo_p + 1} rows, found {len(rows)}")
    lines = [
        f"# Go {version} src/internal/strconv/pow10tab.go sha256 {hashlib.sha256(raw).hexdigest()}",
        "# p hi lo   (pm = hi*2^64 - lo, pm = ceil(10^p * 2^be), be from the source comment)",
    ]
    for want_p, (hi, lo, p, be) in zip(range(lo_p, hi_p + 1), rows):
        if int(p) != want_p:
            sys.exit(f"row for 1e{p} where 1e{want_p} was expected")
        lines.append(f"{want_p} {hi} {lo} {be}")
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
