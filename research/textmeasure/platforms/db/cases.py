"""Deterministic strings for the database column oracle (run.py).

Each line: n <TAB> code points (hex). n is the declared column length; the
strings sit around it in every unit a database might count (code points,
UTF-16 units, UTF-8 bytes) and probe the rules that are not plain counting:
excess trailing spaces, other kinds of space, NUL, characters outside the
BMP, noncharacters, combining sequences.

  python3 -I cases.py [SEED] > cases.txt
"""
import random
import sys

PIECES = [
    "a", "Z", "0", " ", "  ", "\t", "\u00a0", "\u3000", "\u00e9", "e\u0301", "\u00df",
    "\uac00", "\ud55c", "\u1112\u1161\u11ab", "\u4e00", "\u3042", "\u20ac", "\u2603",
    "\U0001f600", "\U0001f44d\U0001f3fd", "\U0001f468\u200d\U0001f469\u200d\U0001f467",
    "\U0001f1f0\U0001f1f7", "\U00020000", "\U0001d11e", "\u200b", "\ufeff", "\uffff",
    "\u0000", "\x7f", "\u0085", "\n", "\r\n", "\r", "\x0b", "\x0c", "\x1c",
]
NS = [1, 2, 3, 4, 6, 10]


def units(s):
    return len(s.encode("utf-16-le")) // 2


def gen(rng, n):
    out = []
    # Random mixtures around the limit.
    for _ in range(40):
        k = rng.randint(max(0, n - 2), n + 3)
        s = "".join(rng.choice(PIECES) for _ in range(k))
        out.append(s)
    # Exactly n of one piece, then one more, in each unit.
    for p in ["a", "\u00e9", "\uac00", "\U0001f600", "\U00020000", "\u3000", "\u0000", "\uffff"]:
        for extra in (0, 1):
            out.append(p * (n + extra))
    # Fitting text followed by excess spaces or other blanks.
    for tail in [" ", "  ", "   ", "\t", " \t", "\t ", "\u00a0", "\u3000", " a", "\n", "\r", "\x0b", "\x0c", "\x1c", "\u0085", " \u0000"]:
        for base in ["a" * n, "\uac00" * n, "\U0001f600" * n, "a" * max(n - 1, 0), "\U0001f600" * max(n // 2, 0)]:
            out.append(base + tail)
    # Leading spaces, only spaces, empty.
    out += [" " * (n + 1), " " * n, "", " " + "a" * n, "a" * n + " " * (n + 5)]
    # Emoji that straddle a UTF-16 or byte limit.
    out += ["a" * (n - 1) + "\U0001f600" if n >= 1 else "\U0001f600", "\U0001f600" * ((n + 1) // 2)]
    return out


def main():
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else 29
    rng = random.Random(seed)
    seen = set()
    lines = []
    for n in NS:
        for s in gen(rng, n):
            if (n, s) in seen:
                continue
            seen.add((n, s))
            lines.append("%d\t%s\n" % (n, " ".join("%04X" % ord(c) for c in s)))
    # Long columns: Oracle VARCHAR2(n CHAR) also stops at 4000 bytes.
    for s in ["\uac00" * 1333, "\uac00" * 1334, "\U0001f600" * 1000, "\U0001f600" * 1001, "a" * 2000 + " ", "a" * 2001]:
        lines.append("%d\t%s\n" % (2000, " ".join("%04X" % ord(c) for c in s)))
    sys.stdout.write("".join(lines))


main()
