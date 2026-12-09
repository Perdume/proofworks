#!/usr/bin/env python3
"""Check records.toml: every [[record]] has n < previous, matches the bound in
BOUNDS.tsv, and its array file passes tools/verify_sca.py with n rows.

    tools/check_records.py RECORDS.toml BOUNDS.tsv
"""
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    records_path, bounds_path = sys.argv[1], sys.argv[2]
    bounds = {}
    for line in open(bounds_path):
        if line.startswith("#") or line.startswith("t\t"):
            continue
        f = line.rstrip("\n").split("\t")
        bounds[(int(f[0]), int(f[1]))] = int(f[3])
    recs, cur = [], None
    for line in open(records_path):
        line = line.split("#", 1)[0].strip()
        if line == "[[record]]":
            cur = {}
            recs.append(cur)
        elif cur is not None:
            m = re.match(r"(\w+)\s*=\s*(.+)", line)
            if m:
                cur[m.group(1)] = m.group(2).strip().strip('"')
    ok = True
    for r in recs:
        t, v, n, prev = int(r["t"]), int(r["v"]), int(r["n"]), int(r["previous"])
        if not n < prev:
            print(f"FAIL record t={t} v={v}: n={n} is not below previous={prev}")
            ok = False
        if bounds.get((t, v)) != prev:
            print(f"FAIL record t={t} v={v}: previous={prev} but bounds.tsv says {bounds.get((t, v))}")
            ok = False
        path = os.path.join(HERE, r["array"])
        p = subprocess.run([sys.executable, os.path.join(HERE, "tools", "verify_sca.py"), path],
                           capture_output=True, text=True)
        if p.returncode != 0 or f"SCA({n}; {t}, {v})" not in p.stdout:
            print(f"FAIL record t={t} v={v}: {p.stdout.strip()}")
            ok = False
    print(f"gate: {len(recs)} records checked (n < previous, array verified)")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
