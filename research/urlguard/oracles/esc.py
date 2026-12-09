"""Shared escaping of the oracle TSV files (same rules in esc.js, main.go and
the Rust tests): \\\\ \\t \\n \\r, \\u{X} for other controls, \\xHH for a byte
that is not valid UTF-8, \\N for None/absent, \\E for an error."""


def esc(s):
    if s is None:
        return "\\N"
    o = []
    for ch in s:
        c = ord(ch)
        if ch == "\\":
            o.append("\\\\")
        elif ch == "\t":
            o.append("\\t")
        elif ch == "\n":
            o.append("\\n")
        elif ch == "\r":
            o.append("\\r")
        elif c < 0x20 or c == 0x7F or 0x80 <= c <= 0x9F or c in (0x2028, 0x2029):
            o.append("\\u{%x}" % c)
        else:
            o.append(ch)
    r = "".join(o)
    return "\\u{23}" + r[1:] if r.startswith("#") else r


def unesc(s):
    if s == "\\N":
        return None
    out, i = [], 0
    while i < len(s):
        ch = s[i]
        if ch != "\\":
            out.append(ch)
            i += 1
            continue
        n = s[i + 1]
        if n == "u":
            j = s.index("}", i)
            out.append(chr(int(s[i + 3:j], 16)))
            i = j + 1
            continue
        out.append({"\\": "\\", "t": "\t", "n": "\n", "r": "\r"}[n])
        i += 2
    return "".join(out)


def read_inputs(path):
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line or line.startswith("#"):
            continue
        rows.append(unesc(line.split("\t")[0]))
    return rows
