#!/usr/bin/env python3
"""Gate: every [[record]] in records.toml names a certificate that exists, has the
claimed shape, passes tools/verify_la.py, and is strictly smaller than the cited
previous size. Minimal TOML subset: [[record]] tables of key = value lines
(strings in double quotes, integers, true/false).

usage: check_records.py records.toml
"""
import os
import subprocess
import sys


def parse(path):
    recs, cur = [], None
    for raw in open(path, encoding="utf-8"):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line == "[[record]]":
            cur = {}
            recs.append(cur)
            continue
        k, v = [x.strip() for x in line.split("=", 1)]
        if v.startswith('"'):
            v = v[1 : v.rindex('"')]
        elif v in ("true", "false"):
            v = v == "true"
        else:
            v = int(v.split("#")[0].strip())
        cur[k] = v
    return recs


def expand(levels):
    out = []
    for tok in levels.replace(",", " ").split():
        if "^" in tok:
            v, n = tok.split("^")
            out += [int(v)] * int(n)
        else:
            out.append(int(tok))
    return out


def main():
    path = sys.argv[1]
    base = os.path.dirname(os.path.abspath(path))
    verifier = os.path.join(base, "tools", "verify_la.py")
    recs = parse(path)
    fail = []
    for r in recs:
        need = ["levels", "t", "d", "bar", "n", "previous", "source", "certificate"]
        miss = [x for x in need if x not in r]
        if miss:
            fail.append(f"record {r}: missing {miss}")
            continue
        bar = "bar" if r["bar"] else ""
        name = f"({r['d']}{bar},{r['t']})-LA({r['n']}; {r['levels']})"
        if not r["n"] < r["previous"]:
            fail.append(f"{name}: not below the cited size {r['previous']}")
        cert = os.path.join(base, r["certificate"])
        if not os.path.exists(cert):
            fail.append(f"{name}: certificate {r['certificate']} missing")
            continue
        hdr, levels = None, None
        for line in open(cert):
            tok = line.split("#")[0].split()
            if not tok:
                continue
            if tok[0] == "la":
                hdr = tok
            elif tok[0] == "levels":
                levels = [int(x) for x in tok[1:]]
                break
        want_levels = expand(r["levels"])
        want = ["la", str(r["n"]), str(len(want_levels)), str(r["d"]), str(r["t"])] + (["bar"] if r["bar"] else [])
        if hdr != want:
            fail.append(f"{name}: certificate header {' '.join(hdr or [])} does not match {' '.join(want)}")
        if levels is not None and levels != want_levels:
            fail.append(f"{name}: certificate levels {levels} do not match {want_levels}")
        out = subprocess.run([sys.executable, verifier, cert], capture_output=True, text=True)
        if out.returncode != 0:
            fail.append(f"{name}: {out.stdout.strip()}")
    print(f"records: {len(recs)} entries")
    if fail:
        for f in fail:
            print("FAIL " + f)
        sys.exit(1)
    print("gate: every record verified by tools/verify_la.py and below its cited size")


if __name__ == "__main__":
    main()
