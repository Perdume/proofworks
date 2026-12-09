#!/usr/bin/env python3
"""Independent re-derivation of floatproof's xjb certificates.

Shares no code with the Rust crate. The xjb arithmetic (tables, h7/h37, the
regular and irregular paths of xjb64 and xjb32) is transcribed again from
xjb's src/ftoa.cpp and src/ftoa_json.cpp at commit 455270a. The model-side
cuts are computed in closed form here, where the Rust derivation finds them by
bisection on its model, so the two must agree on every threshold for the
files to match. The reference, the modular counting and the specification are
the Python ones of check_cert.py (themselves independent of the Rust crate).

usage: check_xjb_cert.py PROOFS_DIR [--jobs N]
"""
import os
import sys
from fractions import Fraction
from math import floor, ceil
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from check_cert import LIMIT, LIMIT_RESIDUES, RADIUS, shortest, count, solutions, spec, norm  # noqa: E402

M64 = (1 << 64) - 1
COMMIT = "455270ae07ebef7e260ea20bc3b626e207bc95c2"


def hi64(x, y):
    return (x * y) >> 64


# ------------------------------------------------------------------ tables
def build_tables():
    ten = 0xA000000000000000
    p64 = {}
    w0, w1, w2 = 0xB2E28CEDD086D011, 0x1E53ED49A96272C8, 0xCC5FC196FEFD7D0C  # 10^-293
    for i in range(617):
        e10 = i - 293
        hi = 1 << 63 if e10 == 0 else (w2 + (1 if 0 <= e10 <= 27 else 0)) & M64
        p64[e10] = (hi, (w1 + 1) & M64)
        h0, h1 = hi64(w0, ten), hi64(w1, ten)
        c0 = (h0 + w1 * ten) & M64
        c1 = ((1 if c0 < h0 else 0) + h1 + w2 * ten) & M64
        c2 = ((1 if c1 < h1 else 0) + hi64(w2, ten)) & M64
        if c2 >> 63:
            w0, w1, w2 = c0, c1, c2
        else:
            w0, w1, w2 = (c0 << 1) & M64, ((c1 << 1) | (c0 >> 63)) & M64, ((c2 << 1) | (c1 >> 63)) & M64
    p32 = {}
    v0, v1 = 0x67DE18EDA5814AF3, 0xCFB11EAD453994BA  # 10^-32
    for i in range(77):
        e10 = i - 32
        p32[e10] = 1 << 63 if e10 == 0 else (v1 + 1) & M64
        h0 = hi64(v0, ten)
        c0 = (h0 + v1 * ten) & M64
        c1 = ((1 if c0 < h0 else 0) + hi64(v1, ten)) & M64
        if c1 >> 63:
            v0, v1 = c0, c1
        else:
            v0, v1 = (c0 << 1) & M64, ((c1 << 1) | (c0 >> 63)) & M64
    h7 = []
    for exp in range(2048):
        q = exp - 1075 + (exp == 0)
        k = (q * 78913) >> 18
        h7.append((q + (((-k - 1) * 217707) >> 16) + 10) & 0xFF)
    h37 = []
    for exp in range(256):
        eb = exp - 150 + (exp == 0)
        k = (eb * 1233) >> 12
        h37.append((37 + eb + ((k * -1701 - 1701) >> 9)) & 0xFF)
    return p64, p32, h7, h37


P64, P32, H7, H37 = build_tables()


# -------------------------------------------------------------- xjb64 model
class B64:
    F, S = 64, 73

    def __init__(self, exp):
        self.exp = exp
        self.e = -1074 if exp == 0 else exp - 1075
        self.k = ((exp - 1075) * 78913) >> 18
        self.hi, self.lo = P64[-self.k - 1]
        self.h7 = H7[exp]
        self.h0 = self.hi >> (10 - self.h7)
        self.M = ((self.hi << 64) | self.lo) << self.h7

    def ok(self, s_lo, s_hi):
        arm = ((((self.exp - 1075) % (1 << 128)) * (78913 << 46) % (1 << 128)) >> 64)
        arm = arm - (1 << 64) if arm >> 63 else arm
        return self.h7 <= 10 and (s_hi << self.h7) < 1 << 64 and arm == self.k

    def decide(self, f, even):
        h = self.h0 + (1 if even else 0)
        half = 0 if f == 1 << 62 else (1 << 63) + 6
        return h > M64 - f, h > f, (f * 10 + half) >> 64

    def thresholds(self):
        ts = []
        for even in (0, 1):
            h = self.h0 + even
            ts += [(1 << 64) - h, h]  # first f with up; first f without down
        for j in range(1, 11):
            ts.append(-((-(j * (1 << 64) - (1 << 63) - 6)) // 10))
        cuts = {Fraction(2 * t - 1, 2) for t in ts if 0 < t <= M64}
        cuts |= {Fraction(2 * (1 << 62) - 1, 2), Fraction(2 * (1 << 62) + 1, 2)}
        return cuts

    def run(self, c):
        y = c << self.h7
        r = y * self.hi + ((y * self.lo) >> 64)
        h64, l64 = r >> 64, r & M64
        dot = ((h64 << 55) & M64) | (l64 >> 9)
        up, down, one = self.decide(dot, c % 2 == 0)
        m_up = (h64 >> 9) + up
        if up or down:
            return norm(m_up, self.k + 1) + (None,)
        return norm(m_up * 10 + one, self.k) + (None if 1 <= one <= 9 else "digit",)

    def head(self):
        return f"shift={self.h7} pow10={self.hi:016x}{self.lo:016x}"


def irregular64(exp, json):
    q = exp - 1075
    k = (q * 315653 - 131072) >> 20
    h = q + ((k * -217707 - 217707) >> 16)
    p = P64[-k - 1][0]
    half = p >> (-h)
    dot = (p << (53 + h)) & M64
    up = half > M64 - dot
    down = (half >> 1) > dot
    m_up = (p >> (11 - h)) + up
    one = ((dot >> (53 + h)) * 5 + (1 << (9 - h))) >> (10 - h)
    if (((dot >> 54) * 5) & 511) > ((half >> 55) * 5):
        one = (((dot >> 54) * 5) >> 9) + 1
    if json:  # ftoa_json.cpp tests the regular path's dot_one after the branch
        b = B64(exp)
        y = (1 << 52) << b.h7
        r = y * b.hi + ((y * b.lo) >> 64)
        special = (((r >> 64) << 55) & M64) | ((r & M64) >> 9)
    else:
        special = dot
    if special == 1 << 62:
        one = 2
    if up or down:
        return norm(m_up, k + 1) + (None,)
    return norm(m_up * 10 + one, k) + (None if 1 <= one <= 9 else "digit",)


# -------------------------------------------------------------- xjb32 model
def digit32(f, arch):
    if arch == "x64":
        return (f * 5 + (1 << 34) - 7 + (f >> 32)) >> 35
    return (f * 10 + (1 << 35) - 7 + (f >> 32)) >> 36


class B32:
    F, S = 36, 64

    def __init__(self, exp, arch):
        self.exp, self.arch = exp, arch
        self.e = -149 if exp == 0 else exp - 150
        self.k = (self.e * 1233) >> 12
        self.p = P32[-self.k - 1]
        self.h37 = H37[exp]
        self.h0 = self.p >> (65 - self.h37)
        self.M = self.p << self.h37

    def ok(self, s_lo, s_hi):
        if not (1 <= self.h37 <= 65 and (s_hi << self.h37) < 1 << 64):
            return False
        h = self.h0 + 1
        return h < 1 << 36 and hi64(s_lo << self.h37, self.p) >= h and hi64(s_hi << self.h37, self.p) + h < 1 << 64

    def decide(self, f, even):
        h = self.h0 + (1 if even else 0)
        return f + h >= 1 << 36, h > f, digit32(f, self.arch)

    def thresholds(self):
        ts = []
        for even in (0, 1):
            h = self.h0 + even
            ts += [(1 << 36) - h, h]
        for j in range(1, 11):
            if self.arch == "x64":
                r, a, sh = j * (1 << 35) - (1 << 34) + 7, 5, 35
            else:
                r, a, sh = j * (1 << 36) - (1 << 35) + 7, 10, 36
            # smallest f with a*f + (f >> 32) >= r; f >> 32 <= 15
            f = max(0, -((-(r - 15)) // a))
            while a * f + (f >> 32) < r:
                f += 1
            ts.append(f)
        return {Fraction(2 * t - 1, 2) for t in ts if 0 < t < 1 << 36}

    def run(self, c):
        hv = hi64(c << self.h37, self.p)
        h = self.h0 + (1 if c % 2 == 0 else 0)
        dot = hv & ((1 << 36) - 1)
        m_up = (((hv + h) & M64) >> 36) & 0xFFFFFFFF
        up_down = m_up > ((((hv - h) & M64) >> 36) & 0xFFFFFFFF)
        one = digit32(dot, self.arch)
        if up_down:
            return norm(m_up, self.k + 1) + (None,)
        return norm(m_up * 10 + one, self.k) + (None if 1 <= one <= 9 else "digit",)

    def head(self):
        return f"shift={self.h37} pow10={self.p:016x}"


def irregular32(exp, arch):
    eb = exp - 150
    k = (eb * 1233 - 512) >> 12
    h37 = 37 + eb + ((k * -1701 - 1701) >> 9)
    p = P32[-k - 1]
    hv = hi64((1 << 23) << h37, p)
    half = (p >> (65 - h37)) + 1
    dot = hv & ((1 << 36) - 1)
    m_up = ((hv + half) >> 36) & 0xFFFFFFFF
    one = digit32(dot, arch)
    if eb in (31 - 150, 214 - 150, 217 - 150):
        one += 1
    up_down = m_up > ((((hv - (half >> 1)) & M64) >> 36) & 0xFFFFFFFF)
    if up_down:
        return norm(m_up, k + 1) + (None,)
    return norm(m_up * 10 + one, k) + (None if 1 <= one <= 9 else "digit",)


# ---------------------------------------------------------- certificate
def outcome(b, frac, even, w):
    up, down, digit = b.decide(frac, even)
    if up or down:
        return ("C", w + up)
    return ("F", 10 * w + digit)


def section(args):
    which, raw, s_lo, s_hi, tag = args
    b = B64(raw) if which == "f64" else B32(raw, which.split()[1])
    F, e, k = b.F, b.e, b.k
    two_f = 1 << F
    fails = []
    if not (Fraction(10) ** k <= Fraction(2) ** e < Fraction(10) ** (k + 1)):
        fails.append(f"{tag}: decimal exponent")
    r = Fraction(2) ** e / Fraction(10) ** (k + 1)
    N, D = r.numerator, r.denominator
    kappa = Fraction(N * two_f, D) - Fraction(b.M, 1 << b.S)
    if not b.ok(s_lo, s_hi) or s_hi * abs(kappa) >= 1 or fails:
        fails.append(f"{tag}: unbounded")
        return f"E {tag} e={e} k={k} {b.head()} UNBOUNDED\n", fails, 0, 0, 0, 0
    kden = D << b.S
    knum = abs(N * two_f * (1 << b.S) - b.M * D)
    margin = "exact" if knum == 0 else str(kden.bit_length() - (knum * s_hi).bit_length())
    if kappa < 0:
        margin += "(over)"
    delta = Fraction(N * two_f, 2 * D)

    cuts = b.thresholds()
    cuts.add(delta)
    cuts.add(two_f - delta)
    for j in range(10):
        cuts.add(Fraction((2 * j + 1) * two_f, 20))
    cuts.add(Fraction(0))
    cuts.add(Fraction(two_f))
    cuts = sorted(cuts)

    gaps = 0
    for ca, cb in zip(cuts, cuts[1:]):
        if max(cb - 2 * RADIUS, 0) <= ca:
            continue
        gaps += 1
        rep = floor(ca) + 2
        for even in (False, True):
            if outcome(b, rep, even, 0) != spec(Fraction(rep), delta, two_f, even):
                fails.append(f"{tag}: gap {rep:#x}")

    wins = []
    for c in cuts:
        lo, hi = max(c - RADIUS, Fraction(0)), min(c + RADIUS, Fraction(two_f))
        if wins and lo <= wins[-1][1]:
            wins[-1][1] = max(wins[-1][1], hi)
        else:
            wins.append([lo, hi])

    body = []
    sigs = classes = class_sigs = 0
    nm = N % D
    for lo, hi in wins:
        ylo = ceil(lo * D / two_f)
        yhi = min(floor(hi * D / two_f), D - 1)
        if ylo > yhi:
            continue
        cnt = count(nm, D, s_lo, s_hi, ylo, yhi)
        if cnt == 0:
            continue
        if cnt <= LIMIT:
            for sig in solutions(nm, D, s_lo, s_hi, ylo, yhi):
                want = shortest(sig, e)
                got = b.run(sig)
                body.append(f"S {tag} {sig:#x} {want[0]}e{want[1]}")
                if got[:2] != want or got[2]:
                    fails.append(f"{tag} sig {sig:#x}")
                sigs += 1
            continue
        if yhi - ylo + 1 > LIMIT_RESIDUES:
            fails.append(f"{tag}: unresolved window")
            continue
        inv = pow(nm, -1, D) if D > 1 else 0
        for y in range(ylo, yhi + 1):
            s0 = y * inv % D
            first = s0 if s0 >= s_lo else s0 + (s_lo - s0 + D - 1) // D * D
            if first > s_hi:
                continue
            n_cls = (s_hi - first) // D + 1
            last = first + (n_cls - 1) * D
            pars = [first % 2]
            if n_cls > 1 and (first + D) % 2 != first % 2:
                pars.append((first + D) % 2)
            x = Fraction(y * two_f, D)
            ends = [x - first * kappa, x - last * kappa]
            vlo, vhi = floor(min(ends)), floor(max(ends))
            assert vhi - vlo <= 2
            tags = []
            for odd in pars:
                so = spec(x, delta, two_f, not odd)
                for v in range(vlo, vhi + 1):
                    wq, fr = divmod(v, two_f)
                    if outcome(b, fr, not odd, wq) != so:
                        fails.append(f"{tag}: class y={y}")
                rep = first if first % 2 == odd else first + D
                n = rep * N // D
                d = norm(n + so[1], k + 1) if so[0] == "C" else norm(10 * n + so[1], k)
                if d != shortest(rep, e):
                    fails.append(f"{tag}: structural spec at {rep:#x}")
                tags.append(f" {'odd' if odd else 'even'}:{so[0]}{so[1]}")
            body.append(f"K {tag} y={y:x} first={first:x} count={n_cls}{''.join(tags)}")
            classes += 1
            class_sigs += n_cls

    head = (f"E {tag} e={e} k={k} {b.head()} half_ulp={b.h0:#x} margin={margin} "
            f"cuts={len(cuts)} gaps={gaps} windows={len(wins)} sigs={sigs} classes={classes} class_sigs={class_sigs}\n")
    return head + "".join(l + "\n" for l in body), fails, sigs, classes, class_sigs, gaps


WHAT = {
    "f64": "xjb64 regular path (ftoa.cpp, ftoa_json.cpp; x64 and aarch64)",
    "f32 x64": "xjb32 regular path, x64 digit formula (ftoa.cpp, ftoa_json.cpp)",
    "f32 aarch64": "xjb32 regular path, aarch64 digit formula (ftoa.cpp, ftoa_json.cpp)",
}
FILES = {"f64": "xjb_f64.cert", "f32 x64": "xjb_f32_x64.cert", "f32 aarch64": "xjb_f32_aarch64.cert"}


def derive(which, jobs):
    sb, maxraw, sub_lo = (52, 2046, 2) if which == "f64" else (23, 254, 1)
    plan = [(which, 0, sub_lo, (1 << sb) - 1, "sub")]
    plan += [(which, r, (1 << sb) + 1, (1 << (sb + 1)) - 1, str(r)) for r in range(1, maxraw + 1)]
    with Pool(jobs) as pool:
        parts = pool.map(section, plan, chunksize=8)
    text = (f"# floatproof certificate v1: {WHAT[which]}\n"
            f"# xjb commit {COMMIT} (github.com/xjb714/xjb, 2026-11-19)\n"
            "# Derived by `floatproof xjb-cert gen`; re-derived by `floatproof xjb-cert check` and\n"
            "# independently by tools/check_xjb_cert.py. Line kinds (see PROOF.md, section 7):\n"
            "#   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n"
            "#   S tag sig digits'e'exp   a significand near a decision cut, checked one by one\n"
            "#   K tag y= first= count= ...  a residue class of significands settled together\n"
            "#   I raw digits'e'exp   the power of two with that raw exponent, irregular branch\n"
            "#   V bits digits'e'exp   a value printed from a fixed string\n")
    fails, sigs, classes, class_sigs, gaps = [], 0, 0, 0, 0
    for t, f, s, c, cs, g in parts:
        text += t
        fails += f
        sigs += s
        classes += c
        class_sigs += cs
        gaps += g
    off = 1075 if which == "f64" else 150
    for raw in range(1, maxraw + 1):
        want = shortest(1 << sb, raw - off, raw > 1)
        text += f"I {raw} {want[0]}e{want[1]}\n"
        gots = [irregular64(raw, False), irregular64(raw, True)] if which == "f64" else [irregular32(raw, which.split()[1])]
        for got in gots:
            if got[:2] != want or got[2]:
                fails.append(f"irregular {raw}")
    if which == "f64":
        want = shortest(1, -1074)
        text += f"V 0x1 {want[0]}e{want[1]}\n"
        if want != (5, -324):
            fails.append("2^-1074 fixed string")
    summary = (f"{which}: {len(plan)} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, "
               f"{classes} residue classes covering {class_sigs} significands, {maxraw} powers of two, {len(fails)} failures")
    text += f"T {summary}\n"
    return text, fails, summary


if __name__ == "__main__":
    d = sys.argv[1] if len(sys.argv) > 1 else "proofs"
    jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 4
    ok = True
    for which in ("f64", "f32 x64", "f32 aarch64"):
        text, fails, summary = derive(which, jobs)
        fn = FILES[which]
        stored = open(f"{d}/{fn}").read()
        same = text == stored
        for f in fails[:10]:
            print("  FAIL", f)
        print(f"check_xjb_cert.py {summary}; {fn} {'matches byte for byte' if same else 'DIFFERS'}")
        if not same:
            for i, (a, b) in enumerate(zip(text.splitlines(), stored.splitlines())):
                if a != b:
                    print(f"  first difference at line {i + 1}:\n    python: {a}\n    stored: {b}")
                    break
        ok &= same and not fails
    sys.exit(0 if ok else 1)
