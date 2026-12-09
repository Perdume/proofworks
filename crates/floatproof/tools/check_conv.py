#!/usr/bin/env python3
"""Independent re-derivation of proofs/conv/intconv.cert (PROOF.md section 11).

Own transcription of compiler_builtins 0.1.160 src/float/conv.rs (written over
operator-overloaded bit vectors, so it reads like the Rust source), own reduced
ordered BDDs, own specification and own class partition. Prints the
certificate and compares it byte for byte with the stored one.

    python3 -I tools/check_conv.py [proofs]        check
    python3 -I tools/check_conv.py [proofs] --print

No dependencies beyond the standard library.
"""
import os
import sys

sys.setrecursionlimit(10000)

# --------------------------------------------------------------------------
# BDDs: node 0 = false, 1 = true; level 0 is the root-most variable.

INF = 1 << 30


class Manager:
    def __init__(self):
        self.v = [INF, INF]
        self.l = [0, 1]
        self.h = [0, 1]
        self.uniq = {}
        self.memo = {}

    def mk(self, v, lo, hi):
        if lo == hi:
            return lo
        key = (v, lo, hi)
        n = self.uniq.get(key)
        if n is None:
            n = len(self.v)
            self.v.append(v)
            self.l.append(lo)
            self.h.append(hi)
            self.uniq[key] = n
        return n

    def var(self, level):
        return self.mk(level, 0, 1)

    def ite(self, f, g, h):
        if f == 1:
            return g
        if f == 0:
            return h
        if g == h:
            return g
        if g == 1 and h == 0:
            return f
        key = (f, g, h)
        r = self.memo.get(key)
        if r is not None:
            return r
        V = self.v
        top = min(V[f], V[g], V[h])
        f0, f1 = (self.l[f], self.h[f]) if V[f] == top else (f, f)
        g0, g1 = (self.l[g], self.h[g]) if V[g] == top else (g, g)
        h0, h1 = (self.l[h], self.h[h]) if V[h] == top else (h, h)
        r = self.mk(top, self.ite(f0, g0, h0), self.ite(f1, g1, h1))
        self.memo[key] = r
        return r

    def NOT(self, a):
        return 1 - a if a < 2 else self.ite(a, 0, 1)

    def AND(self, a, b):
        return self.ite(a, b, 0)

    def OR(self, a, b):
        return self.ite(a, 1, b)

    def XOR(self, a, b):
        return self.ite(a, self.NOT(b), b)

    def count(self, roots):
        seen = set()
        stack = [r for r in roots if r > 1]
        while stack:
            n = stack.pop()
            if n in seen:
                continue
            seen.add(n)
            for c in (self.l[n], self.h[n]):
                if c > 1:
                    stack.append(c)
        return len(seen)


# --------------------------------------------------------------------------
# Symbolic bit vectors with Rust's debug-build operator semantics.


class Ctx:
    M = None
    pc = 1
    faults = []


def fault(bad, what):
    if Ctx.M.AND(Ctx.pc, bad) != 0:
        Ctx.faults.append(what)


def bits_of(w, v):
    return [1 if (v >> i) & 1 else 0 for i in range(w)]


def const_value(bits):
    v = 0
    for i, b in enumerate(bits):
        if b == 1:
            v |= 1 << i
        elif b != 0:
            return None
    return v


class BV:
    __slots__ = ("b",)

    def __init__(self, b):
        self.b = b

    @staticmethod
    def k(w, v):
        return BV(bits_of(w, v & ((1 << w) - 1)))

    @property
    def w(self):
        return len(self.b)

    def _o(self, other):
        return other if isinstance(other, BV) else BV.k(self.w, other)

    def _amt(self, k, checked):
        kv = k if isinstance(k, int) else const_value(k.b)
        if kv is None:
            Ctx.faults.append("symbolic shift amount")
            return 0
        if checked and kv >= self.w and Ctx.pc != 0:
            Ctx.faults.append("shift overflow")
        return kv % self.w

    def __lshift__(self, k):
        s = self._amt(k, True)
        return BV([0] * s + self.b[: self.w - s])

    def wrapping_shl(self, k):
        s = self._amt(k, False)
        return BV([0] * s + self.b[: self.w - s])

    def __rshift__(self, k):  # unsigned
        s = self._amt(k, True)
        return BV(self.b[s:] + [0] * s)

    def sar(self, k):  # signed
        s = self._amt(k, True)
        return BV(self.b[s:] + [self.b[-1]] * s)

    def __and__(self, o):
        o = self._o(o)
        M = Ctx.M
        return BV([M.AND(x, y) for x, y in zip(self.b, o.b)])

    def __or__(self, o):
        o = self._o(o)
        M = Ctx.M
        return BV([M.OR(x, y) for x, y in zip(self.b, o.b)])

    def __invert__(self):
        M = Ctx.M
        return BV([M.NOT(x) for x in self.b])

    def _add(self, o, cin):
        M = Ctx.M
        out = []
        c = cin
        for x, y in zip(self.b, o.b):
            t = M.XOR(x, y)
            out.append(M.XOR(t, c))
            c = M.OR(M.AND(x, y), M.AND(t, c))
        return BV(out), c

    def __add__(self, o):
        s, c = self._add(self._o(o), 0)
        fault(c, "add overflow")
        return s

    def wrapping_sub(self, o):
        o = self._o(o)
        s, _ = self._add(~o, 1)
        return s

    def __sub__(self, o):
        o = self._o(o)
        s, c = self._add(~o, 1)
        fault(Ctx.M.NOT(c), "sub overflow")
        return s

    def __neg__(self):  # signed unary minus
        fault(self.eq(1 << (self.w - 1)), "neg overflow")
        return BV.k(self.w, 0).wrapping_sub(self)

    def wrapping_neg(self):
        return BV.k(self.w, 0).wrapping_sub(self)

    def eq(self, o):
        o = self._o(o)
        M = Ctx.M
        r = 1
        for x, y in zip(self.b, o.b):
            r = M.AND(r, M.NOT(M.XOR(x, y)))
        return r

    def lt(self, o):  # unsigned
        o = self._o(o)
        M = Ctx.M
        r = 0
        for x, y in zip(self.b, o.b):  # LSB first; higher bits decide
            r = M.ite(M.XOR(x, y), y, r)
        return r

    def le(self, o):
        o = self._o(o)
        return Ctx.M.NOT(o.lt(self))

    def as_u(self, w):  # `as` from an unsigned type
        return BV((self.b + [0] * w)[:w])

    def as_from_signed(self, w):  # `as` from a signed type
        return BV((self.b + [self.b[-1]] * w)[:w])

    def cast_from(self, w):  # CastFrom::cast_from: debug-asserts the value fits
        lost = 0
        for x in self.b[w:]:
            lost = Ctx.M.OR(lost, x)
        fault(lost, "cast_from loses bits")
        return self.as_u(w)

    def leading_zeros(self):
        r = BV.k(32, self.w)
        for i, x in enumerate(self.b):
            r = select(x, BV.k(32, self.w - 1 - i), r)
        return r


def select(c, a, b):
    M = Ctx.M
    return BV([M.ite(c, x, y) for x, y in zip(a.b, b.b)])


def IF(cond, then, other):
    """`if cond { then() } else { other() }` with path conditions."""
    M = Ctx.M
    saved = Ctx.pc
    pt = M.AND(saved, cond)
    pe = M.AND(saved, M.NOT(cond))
    if pt == 0:
        return other()
    if pe == 0:
        return then()
    Ctx.pc = pt
    a = then()
    Ctx.pc = pe
    b = other()
    Ctx.pc = saved
    return select(cond, a, b)


# --------------------------------------------------------------------------
# The transcription of src/float/conv.rs.

FLOATS = {"f32": (32, 23), "f64": (64, 52), "f128": (128, 112)}


class F:
    def __init__(self, name):
        self.name = name
        self.BITS, self.SIG_BITS = FLOATS[name]
        self.EXP_BITS = self.BITS - self.SIG_BITS - 1
        self.EXP_SAT = (1 << self.EXP_BITS) - 1
        self.EXP_BIAS = self.EXP_SAT >> 1
        self.SIGN_MASK = 1 << (self.BITS - 1)
        self.SIG_MASK = (1 << self.SIG_BITS) - 1
        self.EXP_MASK = ((1 << self.BITS) - 1) & ~(self.SIGN_MASK | self.SIG_MASK)
        self.ONE_BITS = self.EXP_BIAS << self.SIG_BITS


def u32(v):
    return BV.k(32, v)


def exp(I, Fl, n):
    # F::Int::cast_from(F::EXP_BIAS - 1 + I::BITS - n)
    return (u32(Fl.EXP_BIAS - 1 + I) - n).cast_from(Fl.BITS)


def m_adj(Fl, m_base, dropped_bits):
    adj = (dropped_bits - ((dropped_bits >> (Fl.BITS - 1)) & ~m_base)) >> (Fl.BITS - 1)
    return m_base + adj


def repr_(Fl, e, m):
    return (e << Fl.SIG_BITS) + m


def shift_f_lt_i(I, Fl):
    return (I - Fl.BITS) + Fl.EXP_BITS


def shift_f_gt_i(I, Fl, n):
    return u32(Fl.SIG_BITS - I + 1) + n


f32, f64, f128 = F("f32"), F("f64"), F("f128")


def u32_to_f32_bits(i):
    def body():
        n = i.leading_zeros()
        m_base = (i << n) >> f32.EXP_BITS
        adj = (i << n) << (f32.SIG_BITS + 1)
        m = m_adj(f32, m_base, adj)
        e = exp(32, f32, n) - 1
        return repr_(f32, e, m)
    return IF(i.eq(0), lambda: BV.k(32, 0), body)


def u32_to_f64_bits(i):
    def body():
        n = i.leading_zeros()
        m = i.as_u(64) << shift_f_gt_i(32, f64, n)
        e = exp(32, f64, n) - 1
        return repr_(f64, e, m)
    return IF(i.eq(0), lambda: BV.k(64, 0), body)


def u32_to_f128_bits(i):
    def body():
        n = i.leading_zeros()
        m = i.as_u(64) << (shift_f_gt_i(32, f128, n) - 64)
        e = exp(32, f128, n).as_u(64) - 1
        h = (e << (f128.SIG_BITS - 64)) + m
        return h.as_u(128) << 64
    return IF(i.eq(0), lambda: BV.k(128, 0), body)


def u64_to_f32_bits(i):
    n = i.leading_zeros()
    i_m = i.wrapping_shl(n)
    m_base = (i_m >> shift_f_lt_i(64, f32)).as_u(32)
    adj = ((i_m >> f32.EXP_BITS) | (i_m & 0xFFFF)).as_u(32)
    m = m_adj(f32, m_base, adj)
    e = IF(i.eq(0), lambda: BV.k(32, 0), lambda: exp(64, f32, n) - 1)
    return repr_(f32, e, m)


def u64_to_f64_bits(i):
    def body():
        n = i.leading_zeros()
        m_base = (i << n) >> f64.EXP_BITS
        adj = (i << n) << (f64.SIG_BITS + 1)
        m = m_adj(f64, m_base, adj)
        e = exp(64, f64, n) - 1
        return repr_(f64, e, m)
    return IF(i.eq(0), lambda: BV.k(64, 0), body)


def u64_to_f128_bits(i):
    def body():
        n = i.leading_zeros()
        m = i.as_u(128) << shift_f_gt_i(64, f128, n)
        e = exp(64, f128, n) - 1
        return repr_(f128, e, m)
    return IF(i.eq(0), lambda: BV.k(128, 0), body)


def u128_to_f32_bits(i):
    n = i.leading_zeros()
    i_m = i.wrapping_shl(n)
    m_base = (i_m >> shift_f_lt_i(128, f32)).as_u(32)
    d1 = (i_m >> (128 - f32.BITS - f32.SIG_BITS - 1)).as_u(32)
    t = (i_m << f32.BITS) >> f32.BITS
    d2 = BV([Ctx.M.NOT(t.eq(0))]).as_u(32)
    adj = d1 | d2
    m = m_adj(f32, m_base, adj)
    e = IF(i.eq(0), lambda: BV.k(32, 0), lambda: exp(128, f32, n) - 1)
    return repr_(f32, e, m)


def u128_to_f64_bits(i):
    n = i.leading_zeros()
    i_m = i.wrapping_shl(n)
    m_base = (i_m >> shift_f_lt_i(128, f64)).as_u(64)
    adj = ((i_m >> f64.EXP_BITS) | (i_m & 0xFFFF_FFFF)).as_u(64)
    m = m_adj(f64, m_base, adj)
    e = IF(i.eq(0), lambda: BV.k(64, 0), lambda: exp(128, f64, n) - 1)
    return repr_(f64, e, m)


def u128_to_f128_bits(i):
    def body():
        n = i.leading_zeros()
        m_base = (i << n) >> f128.EXP_BITS
        adj = (i << n) << (f128.SIG_BITS + 1)
        m = m_adj(f128, m_base, adj)
        e = exp(128, f128, n) - 1
        return repr_(f128, e, m)
    return IF(i.eq(0), lambda: BV.k(128, 0), body)


UCONV = {
    (32, "f32"): u32_to_f32_bits, (32, "f64"): u32_to_f64_bits, (32, "f128"): u32_to_f128_bits,
    (64, "f32"): u64_to_f32_bits, (64, "f64"): u64_to_f64_bits, (64, "f128"): u64_to_f128_bits,
    (128, "f32"): u128_to_f32_bits, (128, "f64"): u128_to_f64_bits, (128, "f128"): u128_to_f128_bits,
}


def unsigned_abs(i):
    # core: self.wrapping_abs() as uN
    return IF((i >> (i.w - 1)).eq(1), lambda: i.wrapping_neg(), lambda: i)


def signed(I, Fl, i, conv):
    sign_bit = i.sar(I - 1).as_from_signed(Fl.BITS) << (Fl.BITS - 1)
    return conv(unsigned_abs(i)) | sign_bit


def float_to_int(Fl, B, is_signed, fb):
    neg = (fb >> (Fl.BITS - 1)).eq(1)
    fbits = (fb & (((1 << Fl.BITS) - 1) & ~Fl.SIGN_MASK)) if is_signed else fb
    IMAX = (1 << (B - 1)) - 1 if is_signed else (1 << B) - 1
    IMIN = (1 << (B - 1)) if is_signed else 0
    ilog2 = B - 2 if is_signed else B - 1

    def map_inbounds(v):
        return IF(neg, lambda: -v, lambda: v) if is_signed else v

    def out_of_bounds():
        if is_signed:
            return IF(neg, lambda: BV.k(B, IMIN), lambda: BV.k(B, IMAX))
        return BV.k(B, IMAX)

    int_max_exp = Fl.EXP_BIAS + ilog2 + 1
    foobar = Fl.EXP_BIAS + B - 1

    def in_range():
        if B >= Fl.BITS:
            m_base = fbits.cast_from(B) << (B - Fl.SIG_BITS - 1)
        else:
            m_base = (fbits >> (Fl.SIG_BITS - B + 1)).as_u(B)
        m = (BV.k(B, 1) << (B - 1)) | m_base
        s = u32(foobar) - (fbits >> Fl.SIG_BITS).cast_from(32)
        return map_inbounds(m >> s)

    return IF(
        fbits.lt(Fl.ONE_BITS),
        lambda: BV.k(B, 0),
        lambda: IF(
            fbits.lt(u32(int_max_exp).cast_from(Fl.BITS) << Fl.SIG_BITS),
            in_range,
            lambda: IF(fbits.le(Fl.EXP_MASK), out_of_bounds, lambda: BV.k(B, 0)),
        ),
    )


# --------------------------------------------------------------------------
# Functions, classes, specification.

SYMS = [
    ("__floatunsisf", "u32", "f32"), ("__floatunsidf", "u32", "f64"), ("__floatundisf", "u64", "f32"),
    ("__floatundidf", "u64", "f64"), ("__floatuntisf", "u128", "f32"), ("__floatuntidf", "u128", "f64"),
    ("__floatunsitf", "u32", "f128"), ("__floatunditf", "u64", "f128"), ("__floatuntitf", "u128", "f128"),
    ("__floatsisf", "i32", "f32"), ("__floatsidf", "i32", "f64"), ("__floatdisf", "i64", "f32"),
    ("__floatdidf", "i64", "f64"), ("__floattisf", "i128", "f32"), ("__floattidf", "i128", "f64"),
    ("__floatsitf", "i32", "f128"), ("__floatditf", "i64", "f128"), ("__floattitf", "i128", "f128"),
    ("__fixunssfsi", "f32", "u32"), ("__fixunssfdi", "f32", "u64"), ("__fixunssfti", "f32", "u128"),
    ("__fixunsdfsi", "f64", "u32"), ("__fixunsdfdi", "f64", "u64"), ("__fixunsdfti", "f64", "u128"),
    ("__fixunstfsi", "f128", "u32"), ("__fixunstfdi", "f128", "u64"), ("__fixunstfti", "f128", "u128"),
    ("__fixsfsi", "f32", "i32"), ("__fixsfdi", "f32", "i64"), ("__fixsfti", "f32", "i128"),
    ("__fixdfsi", "f64", "i32"), ("__fixdfdi", "f64", "i64"), ("__fixdfti", "f64", "i128"),
    ("__fixtfsi", "f128", "i32"), ("__fixtfdi", "f128", "i64"), ("__fixtfti", "f128", "i128"),
]


def aligned_blocks(lo, hi):
    out = []
    while lo <= hi:
        j = 0
        while lo % (1 << (j + 1)) == 0 and lo + (1 << (j + 1)) - 1 <= hi:
            j += 1
        out.append((lo, j))
        lo += 1 << j
    return out


def class_list(src, dst):
    if src[0] in "ui":
        B = int(src[1:])
        signed_ = src[0] == "i"
        out = [("zero",)]
        top = B - 1 if signed_ else B
        out += [("lead", False, k) for k in range(top)]
        if signed_:
            out += [("lead", True, k) for k in range(top)]
            out.append(("min",))
        return out
    Fl = F(src)
    B = int(dst[1:])
    sat = Fl.EXP_SAT
    last = min(Fl.EXP_BIAS + B, sat - 1)
    out = []
    for neg in (False, True):
        out += [("exp", neg, lo, fr) for lo, fr in aligned_blocks(0, Fl.EXP_BIAS - 1)]
        out += [("exp", neg, e, 0) for e in range(Fl.EXP_BIAS, last + 1)]
        if last + 1 <= sat - 1:
            out += [("exp", neg, lo, fr) for lo, fr in aligned_blocks(last + 1, sat - 1)]
        out.append(("exp", neg, sat, 0))
    return out


def label(c):
    if c[0] == "zero":
        return "zero"
    if c[0] == "min":
        return "-min"
    if c[0] == "lead":
        return ("-" if c[1] else "+") + "k=%d" % c[2]
    s = "-" if c[1] else "+"
    if c[3] == 0:
        return "%sE=%d" % (s, c[2])
    return "%sE=%d..%d" % (s, c[2], c[2] + (1 << c[3]) - 1)


def free_count(src, c):
    if c[0] in ("zero", "min"):
        return 0
    if c[0] == "lead":
        return c[2]
    return c[3] + F(src).SIG_BITS


def magnitude_vector(M, B, c):
    """Bits of the class's magnitude (LSB first): variables below the leading one."""
    if c[0] == "zero":
        return [0] * B
    if c[0] == "min":
        return [0] * (B - 1) + [1]
    k = c[2]
    return [M.var(B - 1 - j) if j < k else (1 if j == k else 0) for j in range(B)]


def float_vector(M, Fl, c):
    _, neg, lo, fr = c
    W = Fl.BITS
    out = []
    for j in range(W):
        if j < Fl.SIG_BITS:
            out.append(M.var(W - 1 - j))
        elif j < W - 1:
            ej = j - Fl.SIG_BITS
            out.append(M.var(W - 1 - j) if ej < fr else (lo >> ej) & 1)
        else:
            out.append(1 if neg else 0)
    return out


def spec_i2f(M, Fl, a, k, negative):
    """Nearest float to magnitude a (leading one at k), ties to even; from the
    definition: compare the discarded tail with half an ulp."""
    W = Fl.BITS
    if k is None:
        return [0] * W, "exact"
    p = Fl.SIG_BITS + 1
    e = Fl.EXP_BIAS + k

    def enc(ex, frac_bits):
        if ex >= Fl.EXP_SAT:
            return bits_of(W, Fl.EXP_MASK)
        return frac_bits + bits_of(W - Fl.SIG_BITS, ex)

    if k < p:
        s = p - 1 - k
        frac = [a[j - s] if j >= s else 0 for j in range(Fl.SIG_BITS)]
        out, fact = enc(e, frac), "exact e=%d" % e
    else:
        d = k - (p - 1)
        H = BV(a[d:k + 1])
        T = BV(a[:d])
        half = 1 << (d - 1)
        above = BV.k(d, half).lt(T)
        tie = T.eq(half)
        up = M.OR(above, M.AND(tie, H.b[0]))
        Hn, carry = H._add(BV.k(p, 0), up)
        normal = enc(e, Hn.b[:Fl.SIG_BITS])
        bumped = enc(e + 1, [0] * Fl.SIG_BITS)
        out = [M.ite(carry, x, y) for x, y in zip(bumped, normal)]
        fact = "round e=%d drop=%d" % (e, d)
    if negative:
        out = out[:-1] + [1]
    return out, fact


def spec_f2i(M, Fl, B, signed_, c, x):
    _, neg, lo, fr = c
    hi = lo + (1 << fr) - 1
    IMAX = (1 << (B - 1)) - 1 if signed_ else (1 << B) - 1
    IMIN = (1 << (B - 1)) if signed_ else 0
    frac = BV(x[:Fl.SIG_BITS])
    if lo == Fl.EXP_SAT:
        inf = frac.eq(0)
        sat = bits_of(B, IMIN if neg else IMAX)
        return [M.ite(inf, s, 0) for s in sat], "inf/nan"
    if not signed_ and neg:
        return [0] * B, "negative"
    if hi < Fl.EXP_BIAS:
        return [0] * B, "below 1"
    limit = Fl.EXP_BIAS + (B - 1 if signed_ else B)
    if lo >= limit:
        return bits_of(B, IMIN if neg else IMAX), "saturates"
    assert fr == 0 and lo >= Fl.EXP_BIAS
    sig = x[:Fl.SIG_BITS] + [1]
    sh = lo - Fl.EXP_BIAS - Fl.SIG_BITS
    mag = [sig[j - sh] if 0 <= j - sh < len(sig) else 0 for j in range(B)]
    if neg:
        mag = BV.k(B, 0).wrapping_sub(BV(mag)).b
    return mag, "trunc shift=%d" % sh


def run_class(sym, src, dst, c):
    M = Manager()
    Ctx.M, Ctx.pc, Ctx.faults = M, 1, []
    if src[0] in "ui":
        B = int(src[1:])
        Fl = F(dst)
        a = magnitude_vector(M, B, c)
        negative = c[0] == "min" or (c[0] == "lead" and c[1])
        x = BV(a).wrapping_neg() if negative else BV(a)
        k = None if c[0] == "zero" else (B - 1 if c[0] == "min" else c[2])
        spec, fact = spec_i2f(M, Fl, a, k, negative)
        conv = UCONV[(B, dst)]
        out = signed(B, Fl, x, conv) if src[0] == "i" else conv(x)
    else:
        Fl = F(src)
        B = int(dst[1:])
        xb = float_vector(M, Fl, c)
        spec, fact = spec_f2i(M, Fl, B, dst[0] == "i", c, xb)
        out = float_to_int(Fl, B, dst[0] == "i", BV(xb))
    ok = not Ctx.faults and out.b == spec
    nodes = M.count(out.b)
    name = "%s->%s" % (src, dst)
    line = "C %s %s free=%d nodes=%d %s\n" % (name, label(c), free_count(src, c), nodes, fact)
    return line, ok, nodes, (Ctx.faults[:1] or [""])[0]


def coverage(src, dst, cls):
    """Cube sizes sum to the argument space (per sign for signed magnitudes)
    and the cubes are pairwise disjoint: counted by interval arithmetic."""
    if src[0] in "ui":
        B = int(src[1:])
        groups = {False: [], True: []}
        for c in cls:
            if c[0] == "zero":
                groups[False].append((0, 0))
            elif c[0] == "min":
                groups[True].append((1 << (B - 1), 1 << (B - 1)))
            else:
                groups[c[1]].append((1 << c[2], (1 << (c[2] + 1)) - 1))
        want = {False: (0, (1 << (B - 1)) - 1), True: (1, 1 << (B - 1))} if src[0] == "i" else {False: (0, (1 << B) - 1)}
        for neg, (lo, hi) in want.items():
            iv = sorted(groups[neg])
            nxt = lo
            for a, b in iv:
                if a != nxt:
                    return False
                nxt = b + 1
            if nxt != hi + 1:
                return False
        return True
    Fl = F(src)
    for neg in (False, True):
        iv = sorted((c[2], c[2] + (1 << c[3]) - 1) for c in cls if c[1] == neg)
        nxt = 0
        for a, b in iv:
            if a != nxt:
                return False
            nxt = b + 1
        if nxt != Fl.EXP_SAT + 1:
            return False
    return True


HEADER = (
    "# floatproof certificate v1: compiler_builtins 0.1.160 src/float/conv.rs, every integer <-> float\n"
    "# conversion over every argument (case split + BDDs; PROOF.md section 11). Derived by\n"
    "# `floatproof conv-cert gen`, re-derived by `floatproof conv-cert check` and independently by\n"
    "# tools/check_conv.py. Lines:\n"
    "#   C func class free=<free argument bits> nodes=<shared result BDD nodes> <specification case>\n"
    "#   F func symbol classes=<n> arguments=2^<bits> nodes=<sum> proved\n"
)


def derive():
    text = [HEADER]
    fails = 0
    total = 0
    for sym, src, dst in SYMS:
        cls = class_list(src, dst)
        total += len(cls)
        okf = coverage(src, dst, cls)
        nodes = 0
        for c in cls:
            line, ok, n, why = run_class(sym, src, dst, c)
            text.append(line)
            nodes += n
            if not ok:
                okf = False
                print("  FAIL %s->%s %s %s" % (src, dst, label(c), why))
        bits = int(src[1:]) if src[0] in "ui" else F(src).BITS
        text.append("F %s->%s %s classes=%d arguments=2^%d nodes=%d %s\n" % (src, dst, sym, len(cls), bits, nodes, "proved" if okf else "FAILED"))
        fails += 0 if okf else 1
    text.append("T functions=%d classes=%d failures=%d\n" % (len(SYMS), total, fails))
    return "".join(text), fails


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    d = args[0] if args else "proofs"
    text, fails = derive()
    if "--print" in sys.argv:
        sys.stdout.write(text)
        return 0 if fails == 0 else 1
    path = os.path.join(d, "conv", "intconv.cert")
    with open(path) as fh:
        stored = fh.read()
    same = stored == text
    n = text.count("\nC ")
    print("check_conv.py: %d functions, %d classes re-derived independently, %d failures; %s %s" % (len(SYMS), n, fails, path, "matches byte for byte" if same else "DIFFERS"))
    return 0 if same and fails == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
