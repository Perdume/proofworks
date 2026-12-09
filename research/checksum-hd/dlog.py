"""Discrete logarithm base x modulo a primitive degree-64 generator (pure Python).

    python3 -I dlog.py POLY D        # a = log_x(1 + x^D); prints the weight-3
                                     # multiple 1 + x^a + x^D when a < D

Pohlig-Hellman over 2^64 - 1 = 3 * 5 * 17 * 257 * 641 * 65537 * 6700417 with
baby-step giant-step in each prime-order subgroup. Used to turn a published
weight-3 length (Koopman's HD=4 entry) into a witness that `verify_witnesses.py`
can check: if L_3 = D then 1 + x^D = x^a for some a < D.
"""
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402

M = (1 << 64) - 1
PRIMES = [3, 5, 17, 257, 641, 65537, 6700417]


def log_in_subgroup(h, gen, p, g):
    """k in [0, p) with gen^k = h, gen of order p (BSGS)."""
    m = math.isqrt(p) + 1
    baby = {}
    e = 1
    for j in range(m):
        baby.setdefault(e, j)
        e = gf2.mulmod(e, gen, g)
    step = gf2.powmod(gen, p - m, g)  # gen^-m
    y = h
    for i in range(m + 1):
        if y in baby:
            return (i * m + baby[y]) % p
        y = gf2.mulmod(y, step, g)
    raise ValueError("no logarithm: generator not primitive?")


def dlog(y, g):
    residues = []
    for p in PRIMES:
        c = M // p
        k = log_in_subgroup(gf2.powmod(y, c, g), gf2.xpow(c, g), p, g)
        residues.append((k, p))
    a = 0
    for k, p in residues:  # CRT
        mp = M // p
        a = (a + k * mp * pow(mp, -1, p)) % M
    assert gf2.xpow(a, g) == gf2.mod(y, g)
    return a


def main():
    poly = int(sys.argv[1], 16)
    d = int(sys.argv[2])
    g = (1 << 64) | poly
    a = dlog(1 ^ gf2.xpow(d, g), g)
    print(f"log_x(1 + x^{d}) = {a}")
    if a < d:
        print(f"exps=0,{a},{d}")
    else:
        print(f"{a} >= {d}: 1 + x^a + x^{d} is not a weight-3 multiple of degree {d}")
        sys.exit(1)


main()
