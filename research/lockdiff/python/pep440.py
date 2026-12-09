#!/usr/bin/env python3
"""Python's answers for lockdiff's PEP 440 version questions.

  python3 -I pep440.py < pep440-versions.txt > pep440.tsv

Every ordered pair of the listed versions (one per line, kept verbatim, so
leading and trailing spaces count). Output columns:
  a  b  cmp  diff  caret
cmp    packaging.version: -1/0/1, or "invalid" when either does not parse
diff   the change level lockdiff reports, computed from packaging's parsed
       fields by the rule in crates/lockdiff/src/level.rs (node-semver's
       semver.diff on the release segment; is_prerelease as SemVer's
       prerelease; with equal releases a post or local change is patch);
       "null" for equal versions, "-" when invalid
caret  poetry-core: parse_constraint("^" + a).allows(Version.parse(b));
       "-" when invalid
"""
import itertools
import sys

from packaging.version import InvalidVersion, Version
from poetry.core.constraints.version import Version as PVersion
from poetry.core.constraints.version import parse_constraint


def rel(v, i):
    return v.release[i] if i < len(v.release) else 0


def trim(v):
    r = list(v.release)
    while r and r[-1] == 0:
        r.pop()
    return tuple(r)


def level(va, vb):
    if va == vb:
        return "null"
    high, low = (va, vb) if va > vb else (vb, va)
    if low.is_prerelease and not high.is_prerelease:
        if rel(low, 2) == 0 and rel(low, 1) == 0:
            return "major"
        if low.epoch == high.epoch and trim(low) == trim(high):
            if rel(low, 1) != 0 and rel(low, 2) == 0:
                return "minor"
            return "patch"
    pre = "pre" if high.is_prerelease else ""
    if va.epoch != vb.epoch or rel(va, 0) != rel(vb, 0):
        return pre + "major"
    if rel(va, 1) != rel(vb, 1):
        return pre + "minor"
    if rel(va, 2) != rel(vb, 2) or trim(va) != trim(vb):
        return pre + "patch"
    if not va.is_prerelease and not vb.is_prerelease:
        return "patch"
    return "prerelease"


def parse(s):
    try:
        return Version(s)
    except InvalidVersion:
        return None


def main():
    versions = [line.rstrip("\n") for line in sys.stdin if line.rstrip("\n")]
    out = []
    for a, b in itertools.product(versions, repeat=2):
        va, vb = parse(a), parse(b)
        if va is None or vb is None:
            out.append(f"{a}\t{b}\tinvalid\t-\t-")
            continue
        cmp = (va > vb) - (va < vb)
        caret = parse_constraint("^" + a.strip()).allows(PVersion.parse(b.strip()))
        out.append(f"{a}\t{b}\t{cmp}\t{level(va, vb)}\t{str(caret).lower()}")
    sys.stdout.write("\n".join(out) + "\n")


main()
