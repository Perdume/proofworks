"""What the search logs prove: merge the degree ranges every logged run covered.

    from logcov import coverage
    lo, best = coverage("logs/nvme_w10.log", 10)

Every run appends a block to logs/<poly>_w<w>.log ending in a RESULT line.
A run covers a range of degrees in which it enumerated every weight-w
multiple with lowest term x^0:

    (none of degree < N)                       [0, N), nothing found
    (none of degree in [LO, N))                [LO, N), nothing found
    L_w=D (exact: ... of degree < N ...)       [0, N), smallest found D
    L_w=D (exact: ... of degree in [LO, N) ...)  [LO, N), smallest found D

Degrees below w - 1 hold no weight-w polynomial at all. coverage() returns
(lo, best): lo is the largest L such that the runs together enumerated every
degree in [0, L) without finding a weight-w multiple there, and best is the
smallest degree any run found (None if none did). When best is not None and
the runs reach it (lo == best), best is the exact minimum L_w.
"""
import os
import re

_RANGE = re.compile(r"of degree in \[(\d+), (\d+)\)")
_BELOW = re.compile(r"of degree < (\d+)")


def runs(path):
    """[(range_lo, range_hi, found_degree or None, result_line)] for every run."""
    if not os.path.exists(path):
        return []
    out = []
    for block in open(path).read().split("### ")[1:]:
        res = [line for line in block.splitlines() if line.startswith("RESULT")]
        if not res:
            continue  # a run that did not finish proves nothing
        r = res[-1]
        m = _RANGE.search(r)
        if m:
            lo, hi = int(m.group(1)), int(m.group(2))
        else:
            m = _BELOW.search(r)
            if not m:
                raise ValueError(f"{path}: cannot read the range of {r!r}")
            lo, hi = 0, int(m.group(1))
        d = int(r.split("L_w=")[1].split()[0]) if "L_w=" in r else None
        out.append((lo, hi, d, r))
    return out


def coverage(path, w):
    """(lo, best): every degree below lo is free of weight-w multiples (all of
    it enumerated by some logged run); best is the smallest degree found."""
    spans = [(0, w - 1)]
    best = None
    for lo, hi, d, _ in runs(path):
        if d is not None:
            best = d if best is None else min(best, d)
            hi = min(hi, d)  # the run proves nothing found below d only
        spans.append((lo, hi))
    spans.sort()
    end = 0
    for lo, hi in spans:
        if lo > end:
            break
        end = max(end, hi)
    if best is not None:
        end = min(end, best)
    return end, best
