#!/usr/bin/env python3
"""What the real loaders make of a file whose values multiply.

    python3 expansion.py [--levels 7] [--times 10]

The file is `V0=aaaaaaaaaa` followed by LEVELS lines, each TIMES references to the line
before (`V1=${V0}${V0}...`): its last value is 10 * TIMES^LEVELS bytes for a loader that
expands references. Seven levels of ten are 392 bytes of file and 100 MB of value; every
further level is ten times that, so mind the memory of the machine (the loaders hold the
value, and the oracle wrappers print it as JSON).

This is why the models stop at dialect::MAX_EXPANSION: the real loaders do not stop.
Build the oracles first with oracles/build.sh.
"""
import argparse, os, tempfile, time

import run


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--levels", type=int, default=7)
    ap.add_argument("--times", type=int, default=10)
    a = ap.parse_args()
    text = "V0=aaaaaaaaaa\n"
    for i in range(1, a.levels + 1):
        text += "V%d=%s\n" % (i, ("${V%d}" % (i - 1)) * a.times)
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "chain.env")
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        print(f"{len(text)} bytes of file, {a.levels} levels of {a.times} references")
        for o in run.ORACLES:
            t = time.time()
            r = run.run_one(o, [path])[0]
            dt = time.time() - t
            if "ok" in r:
                longest = max(len(v.encode()) for v in r["ok"].values())
                print(f"{o:9s} {dt:5.1f} s  longest value {longest:>13,} bytes  ({len(r['ok'])} variables)")
            else:
                print(f"{o:9s} {dt:5.1f} s  error {r}")


if __name__ == "__main__":
    main()
