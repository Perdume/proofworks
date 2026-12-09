#!/usr/bin/env python3
"""Run every oracle over the rule witnesses (crates/multiguard/corpus/ambiguous/INDEX.tsv)
and print, per rule, what each parser hands the application.

  witness.py [RULE...]
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "oracles"))
from run import ORACLES, run_all  # noqa: E402

INDEX = os.path.join(HERE, "../../crates/multiguard/corpus/ambiguous/INDEX.tsv")


def unesc(s):
    out = bytearray()
    i = 0
    while i < len(s):
        if s[i] == "\\":
            c = s[i + 1]
            if c == "x":
                out.append(int(s[i + 2:i + 4], 16))
                i += 4
                continue
            out += {"\\": b"\\", "r": b"\r", "n": b"\n", "t": b"\t"}[c]
            i += 2
        else:
            out += s[i].encode()
            i += 1
    return bytes(out)


def pretty(v):
    if v.startswith("E:"):
        return "refused (" + v[2:].strip() + ")"
    kind, _, body = v.partition(":")
    if not body:
        return "no parts"
    out = []
    for ent in body.split("|"):
        f = dict(x.split("=", 1) for x in ent.split(";"))
        dec = lambda h: "∅" if h == "-" else (h if h.startswith("!") else repr(bytes.fromhex(h))[2:-1])
        s = dec(f["n"])
        if f["f"] != "-":
            s += f" file={dec(f['f'])}"
        s += f" ={dec(f['d'])[:40]}"
        out.append(s)
    return " | ".join(out)


def load():
    rows = []
    for ln in open(INDEX):
        if ln.startswith("#"):
            continue
        code, case, ct, body, note = ln.rstrip("\n").split("\t")
        rows.append((code, case, unesc(ct), unesc(body), note))
    return rows


def main():
    rows = [r for r in load() if not sys.argv[1:] or r[0] in sys.argv[1:]]
    lines = [f"{code}\t{ct.hex()}\t{body.hex()}\n" for code, _, ct, body, _ in rows]
    views = run_all(lines)
    for code, case, ct, body, note in rows:
        print(f"== {code} ({case}, {note})\n   Content-Type: {ct!r}\n   body: {body!r}"[:600])
        groups = {}
        for o in ORACLES:
            groups.setdefault(pretty(views[o][code]), []).append(o)
        for p, os_ in groups.items():
            print(f"   {', '.join(os_):40} {p}")


if __name__ == "__main__":
    main()
