#!/usr/bin/env python3
"""Compare stored arrays with the published bounds.

    tools/check_catalog.py BOUNDS.tsv RECORDS.toml ARRAY...

For each array (header '# SCA(N; t, v)'): N must not be below the lower
bound; an array marked '# exact' must have N equal to a proved value (exact
= yes in BOUNDS); an array below the best published upper bound must be a
[[record]] or [[candidate]] in RECORDS. Prints how each size compares. Exit 0 when all hold.
"""
import re
import sys

HEAD = re.compile(r"#\s*SCA\((\d+);\s*(\d+),\s*(\d+)\)")


def main():
    bounds_path, records_path, arrays = sys.argv[1], sys.argv[2], sys.argv[3:]
    bounds = {}
    for line in open(bounds_path):
        if line.startswith("#") or line.startswith("t\t"):
            continue
        f = line.rstrip("\n").split("\t")
        bounds[(int(f[0]), int(f[1]))] = (int(f[2]), int(f[3]), f[4] == "yes")
    recorded = set()
    cur = {}
    for line in open(records_path):
        line = line.split("#", 1)[0].strip()
        if line in ("[[record]]", "[[candidate]]"):
            cur = {}
        m = re.match(r"(\w+)\s*=\s*(.+)", line)
        if m:
            cur[m.group(1)] = m.group(2).strip().strip('"')
            if "array" in cur and "t" in cur and "v" in cur:
                recorded.add((int(cur["t"]), int(cur["v"])))
    ok = True
    tally = {"equal": 0, "above": 0, "below": 0, "no bound": 0}
    for path in arrays:
        text = open(path).read()
        m = HEAD.search(text)
        n, t, v = map(int, m.groups())
        exact = "\n# exact" in "\n" + text
        if (t, v) not in bounds:
            tally["no bound"] += 1
            if exact:
                print(f"FAIL {path}: marked exact but bounds.tsv has no (t={t}, v={v})")
                ok = False
            continue
        lo, up, proved = bounds[(t, v)]
        if n < lo:
            print(f"FAIL {path}: {n} rows is below the lower bound {lo}")
            ok = False
        if exact and not (proved and n == up):
            print(f"FAIL {path}: marked exact but bounds.tsv says lower {lo}, upper {up}, exact {proved}")
            ok = False
        if n < up:
            tally["below"] += 1
            if (t, v) not in recorded:
                print(f"FAIL {path}: {n} rows beats the published {up} but is not in records.toml "
                      "([[record]] or [[candidate]])")
                ok = False
        elif n == up:
            tally["equal"] += 1
        else:
            tally["above"] += 1
            print(f"note {path}: {n} rows, best published {up}")
    print(f"gate: {len(arrays)} stored arrays vs bounds.tsv: {tally['equal']} equal the best published size, "
          f"{tally['below']} below (in records.toml), {tally['above']} above, {tally['no bound']} without a published bound")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
