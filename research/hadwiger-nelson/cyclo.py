"""Exact arithmetic in Z[xi]/Phi_n(xi), xi = exp(2*pi*i/n), for unit-distance graphs.

A point of the plane is the complex number z = (c_0 + c_1 xi + ... + c_{d-1} xi^{d-1}) / D
with integer c_k, d = phi(n), and a common denominator D. Two points p, q are at unit
distance exactly when (p - q) * conj(p - q) = 1, i.e. when the numerator difference
e = c_p - c_q satisfies e * conj(e) = D^2 in Z[xi]. conj(xi) = xi^(n-1).
Everything here is integer arithmetic; floats are only used as a pre-filter.
"""
import math
from functools import lru_cache


def poly_mul(a, b):
    r = [0] * (len(a) + len(b) - 1)
    for i, x in enumerate(a):
        if x:
            for j, y in enumerate(b):
                r[i + j] += x * y
    return r


def poly_divmod_monic(a, m):
    a = list(a)
    dm = len(m) - 1
    q = [0] * max(1, len(a) - dm)
    for i in range(len(a) - 1, dm - 1, -1):
        c = a[i]
        if c:
            q[i - dm] = c
            for j in range(dm + 1):
                a[i - dm + j] -= c * m[j]
    return q, a[:dm]


@lru_cache(None)
def cyclotomic(n):
    """Coefficients (low degree first) of the n-th cyclotomic polynomial."""
    p = [-1] + [0] * (n - 1) + [1]  # x^n - 1
    for d in range(1, n):
        if n % d == 0:
            p, r = poly_divmod_monic(p, list(cyclotomic(d)))
            assert not any(r)
    while len(p) > 1 and p[-1] == 0:
        p.pop()
    return tuple(p)


class Field:
    def __init__(self, n):
        self.n = n
        self.phi = list(cyclotomic(n))
        self.d = len(self.phi) - 1
        # xi^k reduced, for k in 0..2n
        self.pow = []
        for k in range(2 * n):
            v = [0] * (k + 1)
            v[k] = 1
            _, r = poly_divmod_monic(v, self.phi)
            r = r + [0] * (self.d - len(r))
            self.pow.append(tuple(r))
        self.zf = [complex(math.cos(2 * math.pi * k / n), math.sin(2 * math.pi * k / n)) for k in range(self.d)]

    def reduce(self, a):
        if len(a) <= self.d:
            return tuple(a) + (0,) * (self.d - len(a))
        _, r = poly_divmod_monic(a, self.phi)
        return tuple(r) + (0,) * (self.d - len(r))

    def mul(self, a, b):
        return self.reduce(poly_mul(a, b))

    def add(self, a, b):
        return tuple(x + y for x, y in zip(a, b))

    def sub(self, a, b):
        return tuple(x - y for x, y in zip(a, b))

    def conj(self, a):
        r = [0] * self.d
        for k, c in enumerate(a):
            if c:
                p = self.pow[(self.n - k) % self.n]
                for j in range(self.d):
                    r[j] += c * p[j]
        return tuple(r)

    def norm2(self, a):
        """a * conj(a) as an element (it is real)."""
        return self.mul(a, self.conj(a))

    def xi_pow(self, k):
        return self.pow[k % self.n]

    def rot(self, a, k):
        """Multiply by xi^k."""
        return self.mul(a, self.pow[k % self.n])

    def to_complex(self, a, D=1):
        return sum(c * z for c, z in zip(a, self.zf)) / D

    def is_int(self, a, value):
        return a[0] == value and not any(a[1:])
