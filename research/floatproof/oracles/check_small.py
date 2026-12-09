#!/usr/bin/env python3
"""Independent check of floatproof's small-format digits (f16, bf16, E4M3, E5M2).

Nothing here shares code with the crate. Round-trip semantics come from
ml_dtypes' (and numpy's) own float64 -> format conversion; shortness and
closeness are re-derived with Python's exact Fractions:

  1. round trip: float(digits e exp) converted to the format gives the bits back;
  2. shortest: for every shorter length L, neither L-digit neighbour of the
     value (floor and ceil on the 10^(e10-L+1) grid) round-trips, and no
     other L-digit decimal can, being farther away on the same side;
  3. closest: at the output's length, the output is the closest round-tripping
     neighbour, ties broken to the even digit (ties-to-even column) or away
     from zero (std column);
  4. numpy's own Dragon4 (format_float_scientific, unique=True) for float16,
     compared digit for digit, with every difference classified.

usage: check_small.py FLOATPROOF_BIN
"""
import subprocess, sys
from fractions import Fraction
import numpy as np
import ml_dtypes

BIN = sys.argv[1] if len(sys.argv) > 1 else "target/release/floatproof"
TYPES = {"f16": (np.float16, np.uint16), "bf16": (ml_dtypes.bfloat16, np.uint16),
         "e4m3": (ml_dtypes.float8_e4m3fn, np.uint8), "e5m2": (ml_dtypes.float8_e5m2, np.uint8)}


def ndigits(m):
    return len(str(m))


def floor_log10(x):  # x: positive Fraction
    e = len(str(x.numerator)) - len(str(x.denominator))
    while Fraction(10) ** e > x:
        e -= 1
    while Fraction(10) ** (e + 1) <= x:
        e += 1
    return e


def check(name):
    t, ut = TYPES[name]
    out = subprocess.run([BIN, "digits", name], capture_output=True, text=True, check=True).stdout
    rows = [list(map(int, l.split("\t"))) for l in out.splitlines()]
    bits_arr = np.array([r[0] for r in rows], dtype=ut)
    vals = bits_arr.view(t).astype(np.float64)

    def rt(d, e, want):  # does d*10^e read back as `want` bits?
        x = np.array([float(f"{d}e{e}") if d else 0.0], dtype=np.float64).astype(t)
        return int(x.view(ut)[0]) == want

    stats = {"values": 0, "rt_fail": 0, "not_shortest": 0, "not_closest": 0}
    for (bits, de, ee, ds, es), v in zip(rows, vals):
        if v == 0:
            continue
        stats["values"] += 1
        sign = -1 if v < 0 else 1
        exact = Fraction(abs(float(v)))
        e10 = floor_log10(exact)
        for rule, d, e in (("even", de, ee), ("std", ds, es)):
            if not rt(sign * d, e, bits):
                stats["rt_fail"] += 1
                continue
            L = ndigits(d)
            # 2. no shorter decimal round-trips
            for l in range(1, L):
                g = Fraction(10) ** (e10 - l + 1)
                lo = (exact // g) * g
                hi = lo + g if lo != exact else lo
                for c in (lo, hi):
                    if c > 0 and rt(sign * c.numerator, 0, bits) if c.denominator == 1 else False:
                        stats["not_shortest"] += 1
                    elif c > 0 and c.denominator != 1:
                        # write c exactly as digits*10^k
                        k = 0
                        cc = c
                        while cc.denominator != 1:
                            cc *= 10
                            k -= 1
                        if rt(sign * cc.numerator, k, bits):
                            stats["not_shortest"] += 1
            # 3. closest among round-tripping neighbours of the same length
            g = Fraction(10) ** (e10 - L + 1)
            lo = (exact // g) * g
            cands = {lo, lo + g}
            def as_dk(c):
                k = 0
                while c.denominator != 1:
                    c *= 10
                    k -= 1
                n = c.numerator
                while n and n % 10 == 0:
                    n //= 10
                    k += 1
                return n, k
            ok = [c for c in cands if c > 0 and rt(sign * as_dk(c)[0], as_dk(c)[1], bits) and ndigits(as_dk(c)[0]) <= L]
            best = min(abs(c - exact) for c in ok)
            near = [c for c in ok if abs(c - exact) == best]
            if len(near) == 2:
                if rule == "even":
                    near = [c for c in near if as_dk(c)[0] % 2 == 0] or near
                else:
                    near = [max(near)]
            if as_dk(near[0]) != (d, e):
                stats["not_closest"] += 1
                if stats["not_closest"] <= 5:
                    print(f"  {name} {bits:#x} {rule}: got {d}e{e}, expected {as_dk(near[0])}")
    print(f"{name:5}: {stats['values']} non-zero finite values x 2 tie rules: round-trip failures {stats['rt_fail']}, "
          f"shorter decimal exists {stats['not_shortest']}, not closest {stats['not_closest']}")
    bad = stats["rt_fail"] + stats["not_shortest"] + stats["not_closest"]

    if name == "f16":
        diff = ties = 0
        for (bits, de, ee, ds, es), v in zip(rows, vals):
            if v == 0:
                continue
            s = np.format_float_scientific(np.float16(v), unique=True, trim="-")
            m, ex = s.lstrip("-").split("e")
            ip, _, fp = m.partition(".")
            n = int(ip + fp)
            k = int(ex) - len(fp)
            while n % 10 == 0:
                n //= 10
                k += 1
            if (n, k) != (de, ee):
                diff += 1
                if (n, k) == (ds, es):
                    ties += 1
        print(f"f16  : numpy Dragon4 (unique) differs from ties-to-even on {diff} values, "
              f"all {ties} of them exact ties where numpy matches std's rounding up" if diff == ties else
              f"f16  : numpy Dragon4 differs on {diff} values, only {ties} explained by ties")
        bad += diff - ties
    return bad


if __name__ == "__main__":
    total = sum(check(n) for n in ("e4m3", "e5m2", "f16", "bf16"))
    print("check_small: PASS" if total == 0 else f"check_small: FAIL ({total})")
    sys.exit(1 if total else 0)
