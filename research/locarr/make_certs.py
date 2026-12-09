#!/usr/bin/env python3
"""Turn found arrays into per-k certificates for crates/locarr/catalog/records.

Deleting columns of a (1bar,2)-LA leaves a (1bar,2)-LA (the row sets of the remaining
interactions do not change), so one array with K columns and N rows certifies every
k <= K at N rows. For each requested k this writes the first k columns of the source
array, verifies the result with crates/locarr/tools/verify_la.py, and refuses to
write anything that fails.

usage: make_certs.py SRC.la OUTDIR k1 [k2 ...] [--note TEXT]
"""
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
verifier = os.path.join(here, "..", "..", "crates", "locarr", "tools", "verify_la.py")


def main():
    args = sys.argv[1:]
    note = ""
    if "--note" in args:
        i = args.index("--note")
        note = args[i + 1]
        del args[i : i + 2]
    src, out, ks = args[0], args[1], [int(x) for x in args[2:]]
    rows, hdr, comments = [], None, []
    for line in open(src):
        s = line.strip()
        if s.startswith("#"):
            comments.append(s[1:].strip())
            continue
        if not s:
            continue
        w = s.split()
        if w[0] == "la":
            hdr = w
            continue
        if w[0] == "levels":
            assert len(set(w[1:])) == 1, "make_certs.py needs one alphabet size"
            v = w[1]
            continue
        if w[0] == "names":
            continue
        rows.append(w)
    N, K = int(hdr[1]), int(hdr[2])
    assert hdr[3:] == ["1", "2", "bar"], hdr
    os.makedirs(out, exist_ok=True)
    for k in ks:
        assert k <= K, (k, K)
        path = os.path.join(out, f"LA_{N}_{v}^{k}.la")
        kind = {"2": "binary", "3": "ternary"}.get(v, f"{v}-valued")
        with open(path, "w") as f:
            f.write(f"# (1bar,2)-LA({N}; {v}^{k}): {N} tests, {k} {kind} factors\n")
            if k < K:
                f.write(f"# first {k} columns of a {N} x {K} array ({os.path.basename(src)})\n")
            for c in comments:
                f.write(f"# source: {c}\n")
            if note:
                f.write(f"# {note}\n")
            f.write(f"la {N} {k} 1 2 bar\nlevels {' '.join([v] * k)}\n")
            for r in rows:
                f.write(" ".join(r[:k]) + "\n")
        res = subprocess.run([sys.executable, verifier, path], capture_output=True, text=True)
        if res.returncode != 0:
            os.remove(path)
            sys.exit(f"FAIL {path}: {res.stdout.strip()}")
        print(res.stdout.strip())


if __name__ == "__main__":
    main()
