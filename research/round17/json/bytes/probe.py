# Python's json module on each document of cases.json (cases.py says how the
# values are written): json.loads of the bytes, which picks UTF-8, UTF-16 or
# UTF-32 itself, drops a UTF-8 byte order mark and decodes with
# "surrogatepass" (what Flask, Django and Starlette hand it: the request body
# as bytes), and json.loads of the bytes decoded as UTF-8 first (a file opened
# as UTF-8 text). Writes b_py.tsv.
import json
import math
import os

HERE = os.path.dirname(os.path.abspath(__file__))


def text(s):
    out = []
    for ch in s:
        c = ord(ch)
        if ch in '"\\':
            out.append("\\" + ch)
        elif 0x20 <= c < 0x7F:
            out.append(ch)
        else:
            out.append("\\u{%X}" % c)
    return '"' + "".join(out) + '"'


def render(v):
    if v is None:
        return "null"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, float):
        if math.isnan(v):
            return "NaN"
        if math.isinf(v):
            return "Infinity" if v > 0 else "-Infinity"
        if v.is_integer() and abs(v) < 1e21:
            return str(int(v))
        return repr(v)
    if isinstance(v, str):
        return text(v)
    if isinstance(v, list):
        return "[" + ",".join(render(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{" + ",".join(text(k) + ":" + render(v[k]) for k in sorted(v)) + "}"
    raise TypeError(type(v).__name__)


READERS = [
    ("py-bytes", lambda doc: json.loads(doc)),
    ("py-text", lambda doc: json.loads(doc.decode("utf-8"))),
]

with open(os.path.join(HERE, "cases.json"), encoding="ascii") as f:
    cases = json.load(f)
with open(os.path.join(HERE, "b_py.tsv"), "w", encoding="ascii", newline="\n") as out:
    out.write("\t".join(["name", "hex"] + [name for name, _ in READERS]) + "\n")
    for name, hexdoc in cases:
        row = [name, hexdoc]
        for _, read in READERS:
            try:
                row.append(render(read(bytes.fromhex(hexdoc))))
            except Exception:
                row.append("refused")
        out.write("\t".join(row) + "\n")
print("python: %d documents" % len(cases))
