"""How deep CPython's json module reads nested arrays and objects.

Writes n_py.tsv next to this file. Run with: python3 -I nesting_py.py
(or, to try another interpreter without touching the record:
python3.11 -I nesting_py.py /tmp/n_py311.tsv)

`json.loads` is called from the top level of the module on purpose: how deep
it gets depends on what is already on the stack of the caller, and the top of
a script is the most it ever gets. A row is

    point <shape> <depth> <bytes> <fnv-1a of the bytes> read|refused
    limit <shape> <the first depth that is refused, or "none" up to SEARCH_TO>

The Go and Node probes build the same documents; compare.py checks that the
byte counts and hashes agree before it puts the three answers side by side.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SHAPES = ("arrays", "arrays-empty", "objects", "array-first", "object-first")
DEPTHS = (1, 129, 1000, 5000, 9997, 9998, 9999, 10000, 10001, 10002)
SEARCH_TO = 1 << 20


def document(shape, depth):
    """`depth` arrays and objects inside one another, around `1` (or nothing)."""
    def is_array(level):
        if shape in ("arrays", "arrays-empty"):
            return True
        if shape == "objects":
            return False
        return (level % 2 == 0) == (shape == "array-first")

    kinds = [is_array(level) for level in range(depth)]
    inner = "" if shape == "arrays-empty" else "1"
    return "".join("[" if a else '{"a":' for a in kinds) + inner + "".join("]" if a else "}" for a in reversed(kinds))


def fnv1a(data):
    h = 0x811C9DC5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


lines = []
for shape in SHAPES:
    for depth in DEPTHS:
        doc = document(shape, depth)
        try:
            json.loads(doc)
            answer = "read"
        except RecursionError:
            answer = "refused"
        raw = doc.encode("ascii")
        lines.append("point\t%s\t%d\t%d\t%08x\t%s" % (shape, depth, len(raw), fnv1a(raw), answer))
for shape in SHAPES:
    # The deepest document first: if that one is read, there is no limit to find.
    lo, hi = 1, SEARCH_TO + 1
    mid = SEARCH_TO
    while lo < hi:
        try:
            json.loads(document(shape, mid))
            lo = mid + 1
        except RecursionError:
            hi = mid
        mid = (lo + hi) // 2
    lines.append("limit\t%s\t%s" % (shape, lo if lo <= SEARCH_TO else "none"))

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "n_py.tsv")
with open(OUT, "w", encoding="ascii", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
print("py nesting done:", len(lines), "rows,", OUT)
