"""HD=3 lengths (weight-2 multiples): the order of x modulo each generator.

    python3 -I orders.py

x^e + 1 is a multiple of g exactly when the order of x divides e, so the
shortest weight-2 multiple has degree ord(x) and HD >= 3 holds for data words
of up to ord(x) - width bits. For each polynomial this prints the irreducible
factorization over GF(2), the order, and checks it as a certificate:
x^ord = 1 mod g and x^(ord/p) != 1 for every prime p dividing ord (primes by
Miller-Rabin with fixed bases, deterministic below 3.3e24). When (x+1)
divides g there is no odd-weight multiple, so HD=4 equals HD=3.
Exit 1 if any check fails.
"""
import sys
import os

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402

POLYS = [
    ("ecma", "ECMA-182 (CRC-64/XZ, Go ECMA)", 0x42F0E1EBA9EA3693),
    ("iso", "ISO 3309 (CRC-64/GO-ISO)", 0x000000000000001B),
    ("jones", "Jones (CRC-64/REDIS)", 0xAD93D23594C935A9),
    ("nvme", "Rocksoft (CRC-64/NVME)", 0xAD93D23594C93659),
    ("fop64", "Koopman FOP-64", 0x0000000000000057),
    ("6sub8x", "Koopman CRC-64/6sub8x", 0x00000000000000F1),
]

bad = 0
for key, name, p in POLYS:
    g = gf2.full(p)
    fs = gf2.factor(g)
    o = gf2.order(g)
    pf = gf2.ifactor(o)
    ok = gf2.xpow(o, g) == 1 and all(gf2.is_prime(q) for q in pf)
    ok = ok and all(gf2.xpow(o // q, g) != 1 for q in pf)
    even = bin(g).count("1") % 2 == 0
    fac = " * ".join(f"{hex(q)}{'^' + str(e) if e > 1 else ''}" for q, e in fs)
    print(f"{key:7s} {name}")
    print(f"        g = x^64 + 0x{p:016x} = {fac}")
    print(f"        ord(x) = {o} = {' * '.join(f'{q}^{e}' if e > 1 else str(q) for q, e in pf.items())}  [{'ok' if ok else 'FAIL'}]")
    print(f"        HD=3 dataword length {o - 64}{'; (x+1) divides g, so HD=4 is the same' if even else ''}")
    bad += not ok
sys.exit(1 if bad else 0)
