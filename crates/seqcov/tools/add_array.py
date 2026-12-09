#!/usr/bin/env python3
"""Add an array to the catalog: tools/add_array.py ROWS T SOURCE [--exact NOTE]

ROWS holds one row per line (events 0..v-1). Writes catalog/t<T>/v<VV>.sca
with the '# SCA(N; T, V)' header, a source line and the rows, but only when
the file does not exist yet or the new array has fewer rows.
"""
import os
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    rows_path, t, source = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    exact = sys.argv[sys.argv.index("--exact") + 1] if "--exact" in sys.argv else None
    rows = [l.split() for l in open(rows_path) if l.strip() and not l.startswith("#")]
    n, v = len(rows), len(rows[0])
    d = os.path.join(HERE, "catalog", f"t{t}")
    os.makedirs(d, exist_ok=True)
    out = os.path.join(d, f"v{v:02d}.sca")
    if os.path.exists(out):
        old = sum(1 for l in open(out) if l.strip() and not l.startswith("#"))
        if old <= n:
            print(f"{out}: keeping the stored {old} rows (new array has {n})")
            return
    with open(out, "w") as f:
        f.write(f"# SCA({n}; {t}, {v})\n")
        if exact:
            f.write(f"# exact: {exact}\n")
        f.write(f"# source: {source}\n")
        for r in rows:
            f.write(" ".join(r) + "\n")
    print(f"wrote {out}: SCA({n}; {t}, {v})")


if __name__ == "__main__":
    main()
