#!/usr/bin/env python3
"""Python oracle for mimeguard: email.message.Message on every corpus value.

stdin: one escaped value per line (\\xHH escapes); each value is the header
as Python's HTTP layer holds it (bytes decoded as ISO-8859-1).
stdout: `<get_content_type()> cs:<get_content_charset()>`, `<...> nocs`, or
`<...> exc:<ExceptionName>` when get_content_charset() raises.
"""
import sys
from email.message import Message


def unesc(s):
    out = bytearray()
    i = 0
    while i < len(s):
        if s[i] == "\\":
            assert s[i + 1] == "x", s
            out.append(int(s[i + 2:i + 4], 16))
            i += 4
        else:
            out.append(ord(s[i]))
            i += 1
    return bytes(out)


def esc(b):
    return "".join(chr(c) if 0x21 <= c <= 0x7E and c != 0x5C else "\\x%02x" % c for c in b)


out = []
for line in sys.stdin.read().split("\n")[:-1]:
    value = unesc(line).decode("latin-1")
    m = Message()
    m["content-type"] = value
    ct = esc(m.get_content_type().encode("latin-1"))
    try:
        cs = m.get_content_charset()
        r = ct + (" cs:" + esc(cs.encode("latin-1")) if cs is not None else " nocs")
    except Exception as e:  # recorded, so a model mismatch shows it
        r = ct + " exc:" + type(e).__name__
    out.append(r)
sys.stdout.write("\n".join(out) + "\n")
