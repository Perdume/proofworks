"""What CPython's parseaddr makes of comments and groups nested deep.

    python3 -I nesting.py > crates/emailguard/tests/data/nesting-record.tsv

email._parseaddr calls itself for every comment inside a comment (two frames)
and for every group inside a group (one frame), so past the interpreter's
recursion limit parseaddr raises RecursionError instead of returning
(CVE-2023-36632; the CPython developers regard the exception as the intended
answer). emailguard's models of parseaddr answer up to MAX_NESTING (100) levels
of each and call deeper input unmodeled. This script records, with the real
library:

    answer  INPUT  STRICT  LEGACY   what parseaddr(INPUT) and parseaddr(INPUT,
                                    strict=False) return for addresses nested
                                    1 to 100 deep, and for up to 500 comments
                                    or groups in a row: "A" + the address, or
                                    "R" for an empty one
    raises  comments|groups  N      the first depth at which parseaddr raises
                                    RecursionError with the default recursion
                                    limit, called from the top of a script
    frames  plain  N                the lowest recursion limit at which
                                    parseaddr("a@b.c") returns, called from the
                                    top of a script
    frames  SHAPE  N                how much higher than that the limit has to
                                    be for an address with 100 groups around
                                    100 comments

tests/nesting.rs holds the models to the answers and the documentation of
MAX_NESTING to the two measurements. Everything below runs at the top level of
the module on purpose: a helper function would add its own frame to the count.
"""
import sys
from email.utils import parseaddr

MAX_NESTING = 100
DEPTHS = [1, 2, 3, 5, 10, 50, 99, 100]
SHAPES = [
    # comments
    lambda d: "(" * d + ")" * d + "a@b.c",
    lambda d: "a@b.c" + "(" * d + ")" * d,
    lambda d: "a" + "(" * d + "x" + ")" * d + "@b.c",
    lambda d: "a@b" + "(" * d + ")" * d + ".c",
    lambda d: "<" + "(" * d + ")" * d + "a@b.c>",
    lambda d: "(" * d + "a@b.c",
    lambda d: "(" * d + ")" * (d - 1) + "a@b.c",
    lambda d: "(a" * d + ")" * d + " a@b.c",
    lambda d: "(\\(" * d + ")" * d + "a@b.c",
    lambda d: "Name " + "(c" * d + ")" * d + " <a@b.c>",
    lambda d: "(" * d + ")" * d + "(" * d + ")" * d + "a@b.c",
    lambda d: "a@b.c " + "(" * d + '"' + ")" * d,
    # groups
    lambda d: "a:" * d + "a@b.c",
    lambda d: ":" * d + "a@b.c",
    lambda d: "a:" * d + "a@b.c" + ";" * d,
    lambda d: "g:" * d + "<a@b.c>" + ";" * d,
    lambda d: "a:" * d,
    lambda d: "a :" * d + "x@y.z",
    lambda d: "a:" * d + "a@b.c,c@d.e" + ";" * d,
    # both
    lambda d: "a:" * d + "(" * d + ")" * d + "a@b.c",
    lambda d: "a:" * d + "<a@b" + "(" * d + ")" * d + ".c>",
    lambda d: "(" * d + ")" * d + "a:" * d + "a@b.c",
]

# Side by side instead of inside one another: no nesting, whatever the count.
COUNTS = [1, 2, 100, 101, 500]
IN_A_ROW = [
    lambda n: "(c)" * n + "a@b.c",
    lambda n: "a@b.c" + " (c)" * n,
    lambda n: "a" + "(c)" * n + "@b.c",
    lambda n: "g:;" * n + "a@b.c",
    lambda n: "g:a@b.c;" + "(c)" * n,
    lambda n: "g:" + "(c)" * n + "a@b.c;",
]

out = sys.stdout
out.write(f"# What email.utils.parseaddr of CPython {sys.version.split()[0]} makes of nested comments and groups\n")
out.write("# (research/emailguard/oracles/nesting.py; recursion limit %d).\n" % sys.getrecursionlimit())
out.write("# answer\tinput\tstrict\tlegacy\n")
seen = set()
for shape, depth in [(s, d) for s in SHAPES for d in DEPTHS] + [(s, n) for s in IN_A_ROW for n in COUNTS]:
    text = shape(depth)
    assert text.isascii() and text.isprintable() and "\t" not in text, text
    if text in seen:
        continue
    seen.add(text)
    row = ["answer", text]
    for strict in (True, False):
        address = parseaddr(text, strict=strict)[1]
        assert "\t" not in address and "\n" not in address, address
        row.append("A" + address if address else "R")
    out.write("\t".join(row) + "\n")

out.write("# raises\twhat\tfirst depth with RecursionError\n")
depth = 1
while True:
    try:
        parseaddr("(" * depth + ")" * depth + "a@b.c")
    except RecursionError:
        break
    depth += 1
out.write(f"raises\tcomments\t{depth}\n")
depth = 1
while True:
    try:
        parseaddr("a:" * depth + "a@b.c")
    except RecursionError:
        break
    depth += 1
out.write(f"raises\tgroups\t{depth}\n")

out.write("# frames\tshape\trecursion limit needed: of a plain address, and how much more for the others\n")
DEEPEST = [
    ("groups-comments-address", "a:" * MAX_NESTING + "(" * MAX_NESTING + ")" * MAX_NESTING + "a@b.c"),
    ("groups-comment-in-angle-domain", "a:" * MAX_NESTING + "<a@b" + "(" * MAX_NESTING + ")" * MAX_NESTING + ".c>"),
    ("groups-comment-in-angle", "a:" * MAX_NESTING + "<" + "(" * MAX_NESTING + ")" * MAX_NESTING + "a@b.c>"),
    ("groups-comment-in-local", "a:" * MAX_NESTING + "a" + "(" * MAX_NESTING + ")" * MAX_NESTING + "@b.c"),
    ("groups-comment-in-domain", "a:" * MAX_NESTING + "a@" + "(" * MAX_NESTING + ")" * MAX_NESTING + "b.c"),
    ("groups-phrase-comment-angle", "a:" * MAX_NESTING + "x " + "(" * MAX_NESTING + ")" * MAX_NESTING + " <a@b.c>"),
]
default = sys.getrecursionlimit()
needed = {}
for name, text in [("plain", "a@b.c")] + DEEPEST:
    for strict in (True, False):
        limit = 5
        while True:
            sys.setrecursionlimit(limit)
            try:
                parseaddr(text, strict=strict)
                break
            except RecursionError:
                limit += 1
        needed[name] = max(needed.get(name, 0), limit)
sys.setrecursionlimit(default)
out.write(f"frames\tplain\t{needed['plain']}\n")
for name, _ in DEEPEST:
    out.write(f"frames\t{name}\t{needed[name] - needed['plain']}\n")
