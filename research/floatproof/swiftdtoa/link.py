#!/usr/bin/env python3
"""Link gate: the floatproof SwiftDtoa model against the real code.

Inputs: every value the two certificates run through the model (gap
representatives, window points, residue-class representatives, the powers of
two, the brute-forced subnormals: all of them for float80, every 97th for
binary64) and N random bit patterns per format (fixed seed).

Checks, line by line:
  * the C file (SwiftDtoa.cpp of swift-6.2.4, built with g++ by c/build.sh)
    prints exactly the model's C text, binary64 and float80;
  * if a Swift harness binary is given (swift/main.swift compiled with the
    swift-6.4.3 toolchain), Double.description prints exactly the model's
    Swift text (binary64; the float80 certificate is about the C file).

usage: link.py FLOATPROOF_BIN [--random N] [--seed S] [--swift BIN] [--cc BIN]
"""
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def run(cmd, data):
    r = subprocess.run(cmd, input=data, capture_output=True, text=True, check=True)
    return r.stdout.splitlines()


def main():
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    fp = args[0]
    opt = lambda k, d: args[args.index(k) + 1] if k in args else d
    n = int(opt("--random", "1000000"))
    seed = int(opt("--seed", "20261209"))
    swift = opt("--swift", None)
    cc = opt("--cc", None)
    tmp = tempfile.mkdtemp(prefix="swiftdtoa-link-")
    if cc is None:
        cc = os.path.join(tmp, "swiftdtoa-c")
        subprocess.run([os.path.join(HERE, "c", "build.sh"), cc], check=True, stdout=subprocess.DEVNULL)
    rng = random.Random(seed)
    inputs = {}
    for fmt in ("f64", "f80"):
        pts = run([fp, "swiftdtoa-cert", "points", fmt], "")
        if fmt == "f64":
            rnd = [f"f64 {rng.getrandbits(64):x}" for _ in range(n)]
        else:
            rnd = []
            for _ in range(n):
                se = rng.getrandbits(16)
                sig = rng.getrandbits(64)
                if se & 0x7FFF:
                    sig |= 1 << 63  # normal encodings (unnormals print nan)
                rnd.append(f"f80 {se:x} {sig:x}")
        inputs[fmt] = (pts, rnd)
    bad = 0
    for fmt in ("f64", "f80"):
        pts, rnd = inputs[fmt]
        lines = pts + rnd
        data = "\n".join(lines) + "\n"
        model = run([fp, "swiftdtoa-cert", "model"], data)
        c_out = run([cc], data)
        s_out = run([swift], data) if (swift and fmt == "f64") else None
        assert len(model) == len(lines) == len(c_out)
        checked = events = 0
        for i, (inp, m, c) in enumerate(zip(lines, model, c_out)):
            if m == "special":
                continue
            ctext, stext, ev = m.split(" ")
            checked += 1
            events += ev != "-"
            if c != ctext:
                bad += 1
                if bad <= 10:
                    print(f"  {inp}: C prints {c}, model {ctext}")
            if s_out is not None and s_out[i] != stext:
                bad += 1
                if bad <= 10:
                    print(f"  {inp}: Swift prints {s_out[i]}, model {stext}")
        who = "C 6.2.4" + (" and Swift 6.4.3" if s_out is not None else "")
        print(
            f"link {fmt}: {checked} values ({len(pts)} certificate inputs + {len(rnd)} random, seed {seed}) "
            f"equal to {who}; {events} with arithmetic events"
        )
    if bad:
        print(f"link: {bad} differences")
        sys.exit(1)


if __name__ == "__main__":
    main()
