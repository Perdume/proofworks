"""wcwidth per code point, derived from the UCD by the rules of the Python
wcwidth 0.8.3 specification (docs/specs.rst at tag 0.8.3). gen_tables.py
uses this; probe_wcwidth.py checks it against the real library.

Returns -1 (C0/C1 control), 0, 1 or 2; `amb` is the ambiguous_width option.
"""


def zero_width(u, c):
    if c == 0:
        return True
    if c in (0x00AD, 0x115F):  # spec: soft hyphen 1, choseong filler 2
        return False
    if c in u.default_ignorable:
        return True
    gc = u.gc(c)
    if gc in ("Mn", "Me", "Mc"):
        return True
    if gc == "Cf" and c not in u.prepended_concatenation_mark:
        return True
    if c in (0x2028, 0x2029):
        return True
    if 0x1160 <= c <= 0x11FF or 0xD7B0 <= c <= 0xD7FF:
        return True
    return False


def wide(u, c):
    if c == 0x115F:
        return True
    if 0x1F1E6 <= c <= 0x1F1FF:  # regional indicators
        return True
    return u.eaw(c) in ("W", "F") and u.gc(c) != "Mn"


def wcwidth(u, c, amb=1):
    if 0x20 <= c < 0x7F:
        return 1
    if (0 < c < 0x20) or (0x7F <= c < 0xA0):
        return -1
    if zero_width(u, c):
        return 0
    if wide(u, c):
        return 2
    if amb == 2 and u.eaw(c) == "A":
        return 2
    return 1
