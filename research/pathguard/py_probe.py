"""CPython oracle: posixpath, ntpath, pathlib pure paths, urllib.parse.unquote.

Run with `python3 -I py_probe.py` next to cases.txt; writes
../../crates/pathguard/tests/data/py.tsv. ntpath and PureWindowsPath are pure
string code in CPython, so they give Windows semantics on any host.
"""

import ntpath
import os
import posixpath
import sys
from pathlib import PurePosixPath, PureWindowsPath
from urllib.parse import unquote

B = "/srv/app"
W = "C:\\srv\\app"

COLS = [
    "posix.join", "posix.normpath", "posix.normpath_join", "posix.isabs",
    "posix.commonpath", "pure_posix.join", "pure_posix.is_relative_to",
    "nt.join", "nt.normpath", "nt.normpath_join", "nt.isabs", "nt.splitroot",
    "nt.isreserved", "pure_windows.join", "pure_windows.is_relative_to",
    "unquote",
]


def b(v):
    return "T" if v else "F"


def guard(f):
    try:
        return f()
    except Exception as e:  # recorded as an outcome, like the other probes
        return "!" + type(e).__name__


def row(p):
    pj = posixpath.join(B, p)
    nj = ntpath.join(W, p)
    pp = PurePosixPath(B) / p
    wp = PureWindowsPath(W) / p
    return [
        pj,
        posixpath.normpath(p),
        posixpath.normpath(pj),
        b(posixpath.isabs(p)),
        guard(lambda: posixpath.commonpath([B, posixpath.normpath(pj)])),
        str(pp),
        b(pp.is_relative_to(B)),
        nj,
        ntpath.normpath(p),
        ntpath.normpath(nj),
        b(ntpath.isabs(p)),
        "|".join(ntpath.splitroot(p)),
        b(ntpath.isreserved(p)) if p else "F",
        str(wp),
        b(wp.is_relative_to(W)),
        unquote(p),
    ]


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "..", "..", "crates", "pathguard", "tests", "data", "py.tsv")
    with open(os.path.join(here, "cases.txt"), encoding="utf-8") as f:
        cases = [line[:-1] for line in f]
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("# input\t" + "\t".join(COLS) + "\n")
        for p in cases:
            vals = row(p)
            assert len(vals) == len(COLS)
            for v in vals:
                assert "\t" not in v and "\n" not in v, (p, v)
            f.write(p + "\t" + "\t".join(vals) + "\n")
    print(f"py.tsv: {len(cases)} rows", file=sys.stderr)


if __name__ == "__main__":
    main()
