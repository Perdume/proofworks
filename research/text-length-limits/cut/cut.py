import regex  # pip install regex: the standard library has no grapheme clusters


def cut(text, limit, unit_length=len):
    """The longest start of text at most limit long, cut between grapheme clusters.

    unit_length measures one cluster: len for code points (Python len, PostgreSQL,
    MySQL VARCHAR), lambda s: len(s.encode()) for UTF-8 bytes,
    lambda s: len(s.encode("utf-16-le")) // 2 for UTF-16 units, lambda s: 1 for clusters,
    lambda s: len(s.encode("cp949")) for CP949 bytes (raises on a character CP949 lacks).
    """
    used = end = 0
    for m in regex.finditer(r"\X", text):
        n = unit_length(m.group())
        if used + n > limit:
            break
        used, end = used + n, m.end()
    return text[:end]


if __name__ == "__main__":  # cut.sh: lines "UNIT MAX HEX..." in, the cut as hex out
    import sys
    units = {"code_points": len, "utf8": lambda s: len(s.encode()),
             "utf16": lambda s: len(s.encode("utf-16-le")) // 2, "graphemes": lambda s: 1,
             "cp949": lambda s: len(s.encode("cp949"))}
    for line in sys.stdin:
        unit, mx, *hexes = line.split()
        out = cut("".join(chr(int(h, 16)) for h in hexes), int(mx), units[unit])
        print(" ".join(f"{ord(c):04X}" for c in out))
