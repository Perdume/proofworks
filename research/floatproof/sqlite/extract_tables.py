"""Extract SQLite's power-of-ten tables (aBase, aScale, aScaleLo in
powerOfTen(), src/util.c) and the constants the float conversions use from the
amalgamation sqlite3.c into the text form of crates/floatproof/data/sqlite_pow10.txt.

usage: python3 -I extract_tables.py path/to/sqlite3.c > sqlite_pow10.txt
"""
import re
import sys


def main():
    src = open(sys.argv[1], encoding="utf-8", errors="replace").read()
    ver = re.search(r'#define SQLITE_VERSION\s+"([^"]+)"', src).group(1)
    sid = re.search(r'#define SQLITE_SOURCE_ID\s+"([^"]+)"', src).group(1)
    i = src.index("static u64 powerOfTen(int p, u32 *pLo){")
    j = src.index("\n}\n", i)
    body = src[i:j]
    out = [f"# SQLite {ver} ({sid}) powerOfTen() tables, extracted by",
           "# research/floatproof/sqlite/extract_tables.py. Columns: table index hex.",
           "# Each entry is the top 64 (aBase, aScale) or next 32 (aScaleLo) bits of",
           "# 10^k normalized so that bit 63 is set (see the source comments)."]
    for name, ctype in (("aBase", "u64"), ("aScale", "u64"), ("aScaleLo", "unsigned int")):
        a = body.index(f"static const {ctype} {name}[] = {{")
        b = body.index("};", a)
        vals = re.findall(r"0x([0-9a-fA-F]+)", body[a:b])
        for k, v in enumerate(vals):
            out.append(f"{name} {k} {v.lower()}")
    for pat in (r"#define POWERSOF10_FIRST \((-?\d+)\)", r"#define POWERSOF10_LAST\s+\(\+?(-?\d+)\)",
                r"return \(p\*(\d+)\) >> 15", r"return \(p\*(\d+)\) >> 18"):
        m = re.search(pat, src)
        if not m:
            sys.exit(f"pattern not found: {pat}")
    first = int(re.search(r"#define POWERSOF10_FIRST \((-?\d+)\)", src).group(1))
    last = int(re.search(r"#define POWERSOF10_LAST\s+\(\+?(-?\d+)\)", src).group(1))
    k10 = int(re.search(r"pwr10to2\(int p\)\{ return \(p\*(\d+)\) >> 15", src).group(1))
    k2 = int(re.search(r"pwr2to10\(int p\)\{ return \(p\*(\d+)\) >> 18", src).group(1))
    out.append(f"const POWERSOF10_FIRST {first}")
    out.append(f"const POWERSOF10_LAST {last}")
    out.append(f"const pwr10to2 {k10}")
    out.append(f"const pwr2to10 {k2}")
    print("\n".join(out))


if __name__ == "__main__":
    main()
