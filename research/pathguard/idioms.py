"""Replay oracle for the Python checks in crates/pathguard/src/idiom.rs.

Each function is the check's code as the catalog shows it, run by CPython
3.13 on idiom_cases.tsv. Writes ../../crates/pathguard/tests/data/idioms-py.tsv
(`check<TAB>input<TAB>outcome`, outcome `blocked`, `error:<Name>` or
`opens:<path>`).

POSIX checks use os.path / pathlib on this (Linux) host; Path.resolve()
touches the file system, so /srv/app must not exist (asserted). Windows
checks use ntpath / PureWindowsPath, which are pure string code.
"""

import ntpath
import os
import posixpath
import sys
from pathlib import Path, PurePosixPath, PureWindowsPath
from urllib.parse import unquote

BASE = "/srv/app"
WBASE = "C:\\srv\\app"


class Blocked(Exception):
    pass


def py_abspath_startswith(base, p):
    full = os.path.abspath(os.path.join(base, p))
    if not full.startswith(base):
        raise Blocked
    return full


def py_abspath_startswith_sep(base, p):
    full = os.path.abspath(os.path.join(base, p))
    if not full.startswith(base + os.sep):
        raise Blocked
    return full


def py_commonpath(base, p):
    full = os.path.abspath(os.path.join(base, p))
    if os.path.commonpath([base, full]) != base:
        raise Blocked
    return full


def py_pathlib_is_relative_to(base, p):
    full = PurePosixPath(base) / p
    if not full.is_relative_to(base):
        raise Blocked
    return str(full)


def py_pathlib_resolve(base, p):
    full = (Path(base) / p).resolve()
    if not full.is_relative_to(base):
        raise Blocked
    return str(full)


def py_split_dotdot(base, p):
    if ".." in p.split("/"):
        raise Blocked
    return os.path.join(base, p)


def py_replace_dotdot(base, p):
    return os.path.join(base, p.replace("../", ""))


def py_unquote_after_check(base, p):
    if ".." in p or p.startswith("/"):
        raise Blocked
    return os.path.join(base, unquote(p))


def py_win_normpath_startswith_sep(base, p):
    full = ntpath.normpath(ntpath.join(base, p))
    if not full.startswith(base + "\\"):
        raise Blocked
    return full


def py_win_posix_style_check(base, p):
    if ".." in p.split("/") or p.startswith("/"):
        raise Blocked
    return ntpath.join(base, p)


def py_win_pathlib_is_relative_to(base, p):
    full = PureWindowsPath(base) / p
    if not full.is_relative_to(base):
        raise Blocked
    return str(full)


def py_win_unquote_after_check(base, p):
    if ".." in p or p.startswith(("/", "\\")):
        raise Blocked
    return ntpath.join(base, unquote(p))


CHECKS = {
    "py.abspath-startswith": ("posix", py_abspath_startswith),
    "py.abspath-startswith-sep": ("posix", py_abspath_startswith_sep),
    "py.commonpath": ("posix", py_commonpath),
    "py.pathlib-is-relative-to": ("posix", py_pathlib_is_relative_to),
    "py.pathlib-resolve": ("posix", py_pathlib_resolve),
    "py.split-dotdot": ("posix", py_split_dotdot),
    "py.replace-dotdot": ("posix", py_replace_dotdot),
    "py.unquote-after-check": ("posix", py_unquote_after_check),
    "py.win.normpath-startswith-sep": ("windows", py_win_normpath_startswith_sep),
    "py.win.posix-style-check": ("windows", py_win_posix_style_check),
    "py.win.pathlib-is-relative-to": ("windows", py_win_pathlib_is_relative_to),
    "py.win.unquote-after-check": ("windows", py_win_unquote_after_check),
}


def outcome(f, base, p):
    try:
        return "opens:" + f(base, p)
    except Blocked:
        return "blocked"
    except Exception as e:
        return "error:" + type(e).__name__


def main():
    assert os.name == "posix"
    assert not os.path.lexists(BASE) and not os.path.islink("/srv"), "Path.resolve() needs /srv/app absent"
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "idiom_cases.tsv"), encoding="utf-8") as f:
        cases = [line[:-1].split("\t", 1) for line in f]
    out = os.path.join(here, "..", "..", "crates", "pathguard", "tests", "data", "idioms-py.tsv")
    n = 0
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for check, (os_, fn) in CHECKS.items():
            base = BASE if os_ == "posix" else WBASE
            for c_os, p in cases:
                if c_os != os_:
                    continue
                o = outcome(fn, base, p)
                assert "\t" not in o and "\n" not in o
                f.write(f"{check}\t{p}\t{o}\n")
                n += 1
    print(f"idioms-py.tsv: {n} rows", file=sys.stderr)


if __name__ == "__main__":
    main()
