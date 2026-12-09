"""GF(2)[x] arithmetic on Python ints (bit i = coefficient of x^i).

Pure standard library, written independently of the Rust search code: used
by verify_witnesses.py and factor.py to re-check every claim.
"""
import math
import random


def deg(a):
    return a.bit_length() - 1


def mul(a, b):
    r = 0
    while b:
        if b & 1:
            r ^= a
        a <<= 1
        b >>= 1
    return r


def mod(a, m):
    dm = deg(m)
    while a and deg(a) >= dm:
        a ^= m << (deg(a) - dm)
    return a


def divmod2(a, m):
    q = 0
    dm = deg(m)
    while a and deg(a) >= dm:
        s = deg(a) - dm
        q |= 1 << s
        a ^= m << s
    return q, a


def mulmod(a, b, m):
    return mod(mul(a, b), m)


def powmod(a, e, m):
    r = 1
    a = mod(a, m)
    while e:
        if e & 1:
            r = mulmod(r, a, m)
        a = mulmod(a, a, m)
        e >>= 1
    return mod(r, m)


def xpow(e, m):
    """x^e mod m, by square-and-multiply on the exponent."""
    return powmod(2, e, m)


def gcd(a, b):
    while b:
        a, b = b, mod(a, b)
    return a


def sqrt_poly(a):
    """a must be a square (only even powers): return b with b^2 = a."""
    r = 0
    i = 0
    while a:
        if a & 1:
            r |= 1 << i
        a >>= 2
        i += 1
    return r


def derivative(a):
    r = 0
    i = 1
    while (a >> i):
        if (a >> i) & 1 and i % 2 == 1:
            r |= 1 << (i - 1)
        i += 1
    return r


def squarefree(f):
    """List of (g, e) with f = prod g^e, each g squarefree (not nec. irreducible)."""
    out = []
    def rec(f, mult):
        if deg(f) <= 0:
            return
        d = derivative(f)
        if d == 0:
            rec(sqrt_poly(f), mult * 2)
            return
        c = gcd(f, d)
        w, r = divmod2(f, c)
        assert r == 0
        i = 1
        while deg(w) > 0:
            y = gcd(w, c)
            z, r = divmod2(w, y)
            assert r == 0
            if deg(z) > 0:
                out.append((z, i * mult))
            i += 1
            w = y
            c, r = divmod2(c, y)
            assert r == 0
        if deg(c) > 0:
            rec(sqrt_poly(c), mult * 2)
    rec(f, 1)
    return out


def ddf(f):
    """Distinct-degree factorization of a squarefree f: list of (product, d)."""
    out = []
    h = 2  # x
    d = 0
    while deg(f) >= 2 * (d + 1):
        d += 1
        h = mulmod(h, h, f)  # x^(2^d)
        g = gcd(f, h ^ 2)
        if deg(g) > 0:
            out.append((g, d))
            f, r = divmod2(f, g)
            assert r == 0
            h = mod(h, f)
    if deg(f) > 0:
        out.append((f, deg(f)))
    return out


def edf(f, d, rng):
    """Equal-degree splitting (Cantor-Zassenhaus, char 2) of f into degree-d irreducibles."""
    if deg(f) == d:
        return [f]
    while True:
        a = rng.getrandbits(deg(f)) | 1
        # trace map T(a) = a + a^2 + ... + a^(2^(d-1)) mod f
        t = a
        s = a
        for _ in range(d - 1):
            s = mulmod(s, s, f)
            t ^= s
        g = gcd(f, t)
        if 0 < deg(g) < deg(f):
            h, r = divmod2(f, g)
            assert r == 0
            return edf(g, d, rng) + edf(h, d, rng)


def factor(f, seed=1):
    """Irreducible factorization of f over GF(2): sorted list of (p, e)."""
    rng = random.Random(seed)
    res = []
    for g, e in squarefree(f):
        for prod, d in ddf(g):
            for p in edf(prod, d, rng):
                res.append((p, e))
    res.sort()
    return res


def is_irreducible(f):
    fs = factor(f)
    return len(fs) == 1 and fs[0][1] == 1


# ---- integer factorization (for orders) ----

def is_prime(n):
    if n < 2:
        return False
    for p in (2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37):
        if n % p == 0:
            return n == p
    d = n - 1
    s = 0
    while d % 2 == 0:
        d //= 2
        s += 1
    for a in (2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37):
        x = pow(a, d, n)
        if x in (1, n - 1):
            continue
        for _ in range(s - 1):
            x = x * x % n
            if x == n - 1:
                break
        else:
            return False
    return True


def pollard(n, rng):
    if n % 2 == 0:
        return 2
    while True:
        c = rng.randrange(1, n)
        f = lambda v: (v * v + c) % n
        x = y = rng.randrange(2, n)
        d = 1
        while d == 1:
            x = f(x)
            y = f(f(y))
            d = math.gcd(abs(x - y), n)
        if d != n:
            return d


def ifactor(n, rng=None):
    rng = rng or random.Random(7)
    out = {}
    stack = [n]
    while stack:
        m = stack.pop()
        if m == 1:
            continue
        if is_prime(m):
            out[m] = out.get(m, 0) + 1
            continue
        for p in (2, 3, 5, 7, 11, 13):
            if m % p == 0:
                stack += [p, m // p]
                break
        else:
            d = pollard(m, rng)
            stack += [d, m // d]
    return dict(sorted(out.items()))


def order_irreducible(p):
    """Multiplicative order of x modulo an irreducible p (p != x)."""
    d = deg(p)
    n = (1 << d) - 1
    o = n
    for q in ifactor(n):
        while o % q == 0 and xpow(o // q, p) == 1:
            o //= q
    return o


def order(f):
    """Order of x modulo f (f(0) = 1): least e > 0 with x^e = 1 mod f."""
    assert f & 1
    o = 1
    for p, e in factor(f):
        op = order_irreducible(p) if deg(p) > 1 or p != 2 else 1
        if p == 3:  # x + 1
            op = 1
        t = 1
        while t < e:
            t *= 2
        o = o * op * t // math.gcd(o, op * t)
    return o


def full(poly64):
    """64-bit normal-form CRC polynomial (x^64 implicit) to the full int."""
    return (1 << 64) | poly64
