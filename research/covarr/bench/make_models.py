#!/usr/bin/env python3
"""Benchmark instance helpers.

make_models.py instances.tsv OUTDIR   write OUTDIR/<id>.model (PICT format) for
                                      every instance with forbidden combinations
make_models.py --list instances.tsv   one line per instance for run_bench.sh:
                                      id t levels(comma) forbids
"""
import sys


def parse_levels(s):
    out = []
    for part in s.split():
        v, e = part.split("^")
        out += [int(v)] * int(e)
    return out


def instances(path):
    for line in open(path):
        if line.startswith("#") or not line.strip():
            continue
        f = line.rstrip("\n").split("\t")
        yield f[0], int(f[1]), parse_levels(f[2]), f[3]


def model_text(levels, forb):
    lines = ["P%d: %s" % (c, ", ".join("a%d" % x for x in range(v))) for c, v in enumerate(levels)]
    lines.append("")
    for clause in forb.split(";"):
        terms = []
        for a in clause.split("&"):
            p, x = a.split("=")
            terms.append('[P%s] = "a%s"' % (p, x))
        lines.append("NOT (%s);" % " AND ".join(terms))
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    if sys.argv[1] == "--list":
        for iid, t, levels, forb in instances(sys.argv[2]):
            print(iid, t, ",".join(map(str, levels)), forb)
    else:
        for iid, t, levels, forb in instances(sys.argv[1]):
            if forb != "-":
                with open("%s/%s.model" % (sys.argv[2], iid), "w") as f:
                    f.write(model_text(levels, forb))
