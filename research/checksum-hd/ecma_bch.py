"""Check the premises of the ECMA-182 weight-6 proof in RESULTS.md (pure Python).

    python3 -I ecma_bch.py

Proof: g = (x+1)^2 * m1 * m3 * m5 * p17 where m1 = x^15 + x + 1 is primitive
(root a of order n = 32767) and m3, m5 are the minimal polynomials of a^3 and
a^5. A weight-6 multiple f of g of degree D < 2n reduces mod x^n - 1 to a word
of weight <= 6 with zeros a^1..a^6, i.e. a word of a BCH code of designed
distance 7, so the reduction is 0, the exponents pair up as {r, r + n}, and
f = (1 + x^n) h with h of weight 3. (x+1) divides 1 + x^n once (n odd), so
(x+1)^2 | f forces h(1) = 0: impossible for weight 3. Hence D >= 2n = 65534.

This script checks every fact the proof uses, and that every minimum-degree
multiple the exhaustive search logged has the shape (1 + x^n) h it predicts
for D = 2n.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
G = gf2.full(0x42F0E1EBA9EA3693)
M1, M3, M5, P17 = 0x8003, 0x8423, 0x900B, 0x25F39
N = 2**15 - 1


def at_power(m, k):
    """m(a^k) as an element of GF(2)[x]/m1, a = x."""
    r = 0
    for i in range(m.bit_length()):
        if m >> i & 1:
            r ^= gf2.xpow(i * k, M1)
    return r


def main():
    ok = True

    def claim(cond, text):
        nonlocal ok
        print(("ok   " if cond else "FAIL ") + text)
        ok &= bool(cond)

    prod = 1
    for f in (3, 3, M1, M3, M5, P17):
        prod = gf2.mul(prod, f)
    claim(prod == G, "g = (x+1)^2 * m1 * m3 * m5 * p17")
    claim(all(gf2.is_irreducible(f) for f in (M1, M3, M5, P17)), "m1, m3, m5 (degree 15) and p17 (degree 17) are irreducible")
    claim(gf2.order(M1) == N, f"m1 = x^15 + x + 1 is primitive: a = x has order n = {N}")
    claim(at_power(M3, 3) == 0 and at_power(M5, 5) == 0, "m3(a^3) = 0 and m5(a^5) = 0, so g has the zeros a^1 .. a^6 (a^2, a^4, a^6 are conjugates)")
    claim(N % 2 == 1, "n is odd, so (x+1) divides 1 + x^n exactly once")
    # the logged minimum-degree multiples have the predicted shape
    log = open(os.path.join(HERE, "logs", "ecma_w6.log")).read()
    rows = [list(map(int, m.group(1).split(","))) for m in re.finditer(r"HIT w=6 D=65534 exps=([\d,]+)", log)]
    shaped = 0
    for ex in rows:
        res = sorted(e % N for e in ex)
        if all(res[i] == res[i + 1] for i in range(0, 6, 2)) and sum(1 for e in ex if e >= N) == 3:
            shaped += 1
    claim(rows and shaped == len(rows), f"all {len(rows)} logged weight-6 multiples of degree 2n = 65534 have the form (1 + x^n)(1 + x^n + x^a + x^b) the proof leaves open at D = 2n")
    sys.exit(0 if ok else 1)


main()
