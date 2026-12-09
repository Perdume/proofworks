#!/usr/bin/env python3
"""Build or check tests/corpus/{glibc,musl,musl32}.tsv for crates/ipresolve.

Each corpus line is `<hex input>\t<10 oracle columns>` (see oracle.rs). The
inputs come from curated.txt plus generated long strings; the labels come from
running the real C libraries through the oracle binaries.

  corpus.py ORACLE_GLIBC ORACLE_MUSL ORACLE_MUSL32 OUT_DIR          write the corpus
  corpus.py ORACLE_GLIBC ORACLE_MUSL ORACLE_MUSL32 OUT_DIR --check  fail if labels drifted
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def unescape(line):
    if line == "\\e":
        return b""
    out = bytearray()
    i = 0
    b = line.encode("utf-8")
    simple = {ord("t"): 9, ord("n"): 10, ord("r"): 13, ord("v"): 11, ord("f"): 12, ord("\\"): 92}
    while i < len(b):
        c = b[i]
        if c != 0x5C:
            out.append(c)
            i += 1
            continue
        n = b[i + 1]
        if n == ord("x"):
            out.append(int(b[i + 2 : i + 4], 16))
            i += 4
        else:
            out.append(simple[n])
            i += 2
    return bytes(out)


def inputs():
    seen = set()
    result = []

    def add(s):
        if s not in seen and b"\0" not in s:
            seen.add(s)
            result.append(s)

    with open(os.path.join(HERE, "curated.txt"), encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if line.startswith("#"):
                continue
            add(unescape(line))
    # Long strings around musl's 255-byte name limit and glibc's lack of one.
    for total in (100, 253, 254, 255, 256, 300, 1000):
        for tail in (b"177.0.0.1", b"1", b"x7f.1"):
            s = b"0" * (total - len(tail)) + tail
            add(s)
    add(b"a" * 63 + b".com")
    add(b"a" * 64 + b".com")
    add(b".".join([b"a" * 63] * 4))
    add(b"1" * 300)
    return result


def label(oracle, xs):
    data = "".join(x.hex() + "\n" for x in xs).encode()
    out = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode()
    rows = out.splitlines()
    assert len(rows) == len(xs), (oracle, len(rows), len(xs))
    return rows


def main():
    glibc, musl, musl32, out_dir = sys.argv[1:5]
    check = "--check" in sys.argv[5:]
    xs = inputs()
    ok = True
    for name, oracle in (("glibc", glibc), ("musl", musl), ("musl32", musl32)):
        rows = label(oracle, xs)
        text = "".join(f"{x.hex()}\t{r}\n" for x, r in zip(xs, rows))
        path = os.path.join(out_dir, f"{name}.tsv")
        if check:
            with open(path, encoding="utf-8") as f:
                old = f.read()
            if old != text:
                ok = False
                a, b = old.splitlines(), text.splitlines()
                diff = [(x, y) for x, y in zip(a, b) if x != y][:5]
                print(f"corpus {name}: labels differ from {path} (libc drift?)")
                for x, y in diff:
                    print(f"  committed {x}\n  now       {y}")
                if len(a) != len(b):
                    print(f"  {len(a)} committed rows, {len(b)} now")
            else:
                print(f"corpus {name}: {len(xs)} rows reproduce {path} byte for byte")
        else:
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            print(f"corpus {name}: wrote {len(xs)} rows to {path}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
