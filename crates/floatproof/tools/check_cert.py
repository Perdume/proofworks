#!/usr/bin/env python3
"""Independent re-derivation of floatproof's zmij certificates.

Shares no code with the Rust crate. Python's own integers and Fractions
replace floatproof's big integers; the zmij arithmetic is transcribed again
from zmij 1.0.23 src/lib.rs; the shortest-decimal reference is a different
algorithm (search by significant-digit count instead of by decimal grid).
The derivation steps follow PROOF.md; the script prints the certificate text
and compares it byte for byte with the stored files.

usage: check_cert.py PROOFS_DIR [--jobs N]
"""
import sys
from fractions import Fraction
from math import floor, ceil
from multiprocessing import Pool

LIMIT = 256
LIMIT_RESIDUES = 64
RADIUS = 3

# ---------------------------------------------------------------- zmij model
WIDTHS = {
    # name: (frac bits F, exp offset, sig bits, max raw exp, digit bias, special fraction, fixed S)
    "f64": (64, 1075, 52, 2046, (1 << 63) + 6, 1 << 62, 70),
    "f32": (34, 150, 23, 254, 1 << 33, 1 << 32, 64),
}


def dec_exp_of(bin_exp, regular=True):  # compute_dec_exp
    return (bin_exp * 315653 - (0 if regular else 131072)) >> 20


def exp_shift_of(bin_exp, dec_exp):  # compute_exp_shift, before `as u8`
    return bin_exp + ((-dec_exp * 217707) >> 16) + 1


def pow10_sig(i):  # 128-bit significand of 10^i, rounded down
    if i >= 0:
        p = 10 ** i
        l = p.bit_length() - 1
        return p << (127 - l) if l <= 127 else p >> (l - 127)
    p = 10 ** (-i)
    return (1 << (127 + p.bit_length())) // p


class Binade:
    def __init__(self, w, raw):
        F, off, sb, maxraw, bias, special, S = WIDTHS[w]
        self.w, self.F, self.bias, self.special, self.S = w, F, bias, special, S
        self.e = raw - off
        self.k = dec_exp_of(self.e)
        t = exp_shift_of(self.e, self.k + 1) + 6
        assert 0 <= t <= 255
        self.shift = t if w == "f64" else t + 28
        self.pow10 = pow10_sig(-self.k - 1)
        self.hi = self.pow10 >> 64
        self.h0 = self.hi >> (7 - self.shift) if w == "f64" else self.hi >> (65 - self.shift)
        self.M = (self.pow10 << self.shift) if w == "f64" else ((self.hi + 1) << self.shift)

    def decide(self, frac, even):
        h = self.h0 + (1 if even else 0)
        up = frac + h >= (1 << self.F)
        down = h > frac
        digit = (frac * 10 + self.bias) >> self.F
        if frac == self.special:
            digit = 2
        return up, down, digit

    def run(self, sig):  # (value digits, exp, defect)
        q = sig * self.M >> self.S
        integral, frac = q >> self.F, q & ((1 << self.F) - 1)
        up, down, digit = self.decide(frac, sig % 2 == 0)
        integral += up
        if up or down:
            return norm(integral, self.k + 1) + (None,)
        return norm(integral * 10 + digit, self.k) + (None if 1 <= digit <= 9 else "digit",)


def irregular(w, raw):
    F, off, sb, maxraw, bias, special, S = WIDTHS[w]
    e = raw - off
    k = dec_exp_of(e, False)
    shift = exp_shift_of(e, k + 1) + 6
    p10 = pow10_sig(-k - 1)
    hi = p10 >> 64
    p = (p10 * ((1 << sb) << shift)) >> 64
    integral, frac = p >> 70, (p >> 6) & ((1 << 64) - 1)
    half = hi >> (7 - shift)
    up = half > (1 << 64) - 1 - frac
    down = (half >> 1) > frac
    integral += up
    digit = (frac * 10 + (1 << 63) - 1) >> 64
    lo = (((frac - (half >> 1)) % (1 << 64)) * 10 + (1 << 64) - 1) >> 64
    digit = max(digit, lo)
    if up or down:
        return norm(integral, k + 1) + (None,)
    return norm(integral * 10 + digit, k) + (None if 1 <= digit <= 9 else "digit",)


def norm(d, e):
    while d and d % 10 == 0:
        d //= 10
        e += 1
    return d, e


# ------------------------------------------------------------- reference
def shortest(c, q, narrow=False):
    """Fewest significant digits, then closest, then even last digit: by length."""
    v = Fraction(c) * Fraction(2) ** q
    lo = v - Fraction(2) ** (q - (2 if narrow else 1))
    hi = v + Fraction(2) ** (q - 1)
    inc = c % 2 == 0

    def inside(x):
        return (lo < x < hi) or (inc and (x == lo or x == hi))

    e10 = floor_log10(v)
    for L in range(1, 40):
        g = Fraction(10) ** (e10 - L + 1)
        f = (v // g) * g
        cands = [x for x in (f, f + g) if x > 0 and inside(x)]
        if not cands:
            continue
        best = min(abs(x - v) for x in cands)
        near = [x for x in cands if abs(x - v) == best]
        if len(near) == 2:
            near = [x for x in near if dec(x)[0] % 2 == 0] or near
        return dec(near[0])
    raise AssertionError("no decimal")


def floor_log10(x):
    e = len(str(x.numerator)) - len(str(x.denominator))
    while Fraction(10) ** e > x:
        e -= 1
    while Fraction(10) ** (e + 1) <= x:
        e += 1
    return e


def dec(x):
    k = 0
    while x.denominator != 1:
        x *= 10
        k -= 1
    return norm(x.numerator, k)


# --------------------------------------------------------- modular counting
def floor_sum(n, m, a, b):
    """sum_{i<n} floor((a*i + b)/m) for a, b >= 0."""
    ans = 0
    while True:
        if a >= m:
            ans += n * (n - 1) // 2 * (a // m)
            a %= m
        if b >= m:
            ans += n * (b // m)
            b %= m
        y = a * n + b
        if y < m:
            return ans
        n, b = divmod(y, m)
        m, a = a, m


def count(a, m, x0, x1, lo, hi):
    """#{x in [x0, x1] : (a*x mod m) in [lo, hi]}."""
    if x0 > x1:
        return 0
    n = x1 - x0 + 1
    a %= m
    b = a * x0
    return floor_sum(n, m, a, b + m - lo) - floor_sum(n, m, a, b + m - 1 - hi)


def solutions(a, m, x0, x1, lo, hi):
    out, stack = [], [(x0, x1, count(a, m, x0, x1, lo, hi))]
    while stack:
        l, r, c = stack.pop()
        if c == 0:
            continue
        if l == r:
            out.append(l)
            continue
        mid = (l + r) // 2
        cl = count(a, m, l, mid, lo, hi)
        stack += [(mid + 1, r, c - cl), (l, mid, cl)]
    return sorted(out)


# ---------------------------------------------------------- certificate
def spec(x, delta, two_f, even):
    lower = x < delta or (x == delta and even)
    upper = two_f - x < delta or (two_f - x == delta and even)
    assert not (lower and upper)
    if lower:
        return ("C", 0)
    if upper:
        return ("C", 1)
    t = x * 10 / two_f
    d = floor(t)
    r = t - d
    if r > Fraction(1, 2) or (r == Fraction(1, 2) and d % 2 == 1):
        d += 1
    assert 1 <= d <= 9
    return ("F", d)


def model_outcome(b, frac, even, w):
    up, down, digit = b.decide(frac, even)
    if up or down:
        return ("C", w + up)
    return ("F", 10 * w + digit)


def section(args):
    w, raw, s_lo, s_hi, tag = args
    b = Binade(w, raw)
    F, e, k = b.F, b.e, b.k
    two_f = 1 << F
    fails = []
    if not (Fraction(10) ** k <= Fraction(2) ** e < Fraction(10) ** (k + 1)):
        fails.append(f"raw {raw}: decimal exponent")
    if w == "f64":
        shift_ok = b.shift <= 7 and (s_hi << b.shift) < 1 << 64
    else:
        shift_ok = 2 <= b.shift <= 65 and (s_hi << b.shift) < 1 << 64 and b.hi != (1 << 64) - 1
    r = Fraction(2) ** e / Fraction(10) ** (k + 1)
    N, D = r.numerator, r.denominator
    kappa = Fraction(N * two_f, D) - Fraction(b.M, 1 << b.S)
    kabs = abs(kappa)
    if not shift_ok or s_hi * kabs >= 1:
        fails.append(f"raw {raw}: unbounded")
        return f"E {tag} e={e} k={k} shift={b.shift} UNBOUNDED\n", fails, 0, 0, 0, 0
    kden = D << b.S
    knum = abs(N * two_f * (1 << b.S) - b.M * D)
    margin = "exact" if knum == 0 else str(kden.bit_length() - (knum * s_hi).bit_length())
    if kappa < 0:
        margin += "(over)"
    delta = Fraction(N * two_f, 2 * D)

    cuts = set()
    for even in (0, 1):
        h = b.h0 + even
        cuts.add(Fraction(2 * h - 1, 2))
        cuts.add(Fraction(2 * (two_f - h) - 1, 2))
    for j in range(1, 11):
        t = -((-(j * two_f - b.bias)) // 10)
        cuts.add(Fraction(2 * t - 1, 2))
    cuts.add(Fraction(2 * b.special - 1, 2))
    cuts.add(Fraction(2 * b.special + 1, 2))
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
            if model_outcome(b, rep, even, 0) != spec(Fraction(rep), delta, two_f, even):
                fails.append(f"raw {raw}: gap {rep:#x}")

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
                    fails.append(f"raw {raw} sig {sig:#x}")
                sigs += 1
            continue
        if yhi - ylo + 1 > LIMIT_RESIDUES:
            fails.append(f"raw {raw}: unresolved window")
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
            # floor(x - sig*kappa) over the class
            ends = [x - first * kappa, x - last * kappa]
            vlo, vhi = floor(min(ends)), floor(max(ends))
            assert vhi - vlo <= 2
            tags = []
            for odd in pars:
                so = spec(x, delta, two_f, not odd)
                for v in range(vlo, vhi + 1):
                    wq, fr = divmod(v, two_f)
                    if model_outcome(b, fr, not odd, wq) != so:
                        fails.append(f"raw {raw}: class y={y}")
                rep = first if first % 2 == odd else first + D
                n = rep * N // D
                d = norm(n + so[1], k + 1) if so[0] == "C" else norm(10 * n + so[1], k)
                if d != shortest(rep, e):
                    fails.append(f"raw {raw}: structural spec at {rep:#x}")
                tags.append(f" {'odd' if odd else 'even'}:{so[0]}{so[1]}")
            body.append(f"K {tag} y={y:x} first={first:x} count={n_cls}{''.join(tags)}")
            classes += 1
            class_sigs += n_cls

    head = (f"E {tag} e={e} k={k} shift={b.shift} pow10={b.pow10:032x} half_ulp={b.h0:#x} margin={margin} "
            f"cuts={len(cuts)} gaps={gaps} windows={len(wins)} sigs={sigs} classes={classes} class_sigs={class_sigs}\n")
    return head + "".join(l + "\n" for l in body), fails, sigs, classes, class_sigs, gaps


def derive(w, jobs):
    F, off, sb, maxraw, *_ = WIDTHS[w]
    plan = [(w, 1, 1, (1 << sb) - 1, "sub")] + [(w, r, (1 << sb) + 1, (1 << (sb + 1)) - 1, str(r)) for r in range(1, maxraw + 1)]
    with Pool(jobs) as pool:
        parts = pool.map(section, plan, chunksize=8)
    text = (f"# floatproof certificate v1: zmij 1.0.23 to_decimal<{w}> (serde_json 1.0.157)\n"
            "# Derived by `floatproof zmij-cert gen`; re-derived by `floatproof zmij-cert check` and\n"
            "# independently by tools/check_cert.py. Line kinds (see PROOF.md):\n"
            "#   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n"
            "#   S tag sig digits'e'exp   a significand near a decision cut, checked one by one\n"
            "#   K tag y= first= count= ...  a residue class of significands settled together\n"
            "#   I raw digits'e'exp   the power of two 2^(raw-offset), irregular path\n")
    fails, sigs, classes, class_sigs, gaps = [], 0, 0, 0, 0
    for t, f, s, c, cs, g in parts:
        text += t
        fails += f
        sigs += s
        classes += c
        class_sigs += cs
        gaps += g
    for raw in range(1, maxraw + 1):
        want = shortest(1 << sb, raw - off, raw > 1)
        got = irregular(w, raw)
        text += f"I {raw} {want[0]}e{want[1]}\n"
        if got[:2] != want or got[2]:
            fails.append(f"irregular raw {raw}")
    summary = (f"{w}: {len(plan)} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, "
               f"{classes} residue classes covering {class_sigs} significands, {maxraw} powers of two, {len(fails)} failures")
    text += f"T {summary}\n"
    return text, fails, summary


if __name__ == "__main__":
    d = sys.argv[1] if len(sys.argv) > 1 else "proofs"
    jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 4
    ok = True
    for w, fn in (("f32", "zmij_f32.cert"), ("f64", "zmij_f64.cert")):
        text, fails, summary = derive(w, jobs)
        stored = open(f"{d}/{fn}").read()
        same = text == stored
        for f in fails[:10]:
            print("  FAIL", f)
        print(f"check_cert.py {summary}; {fn} {'matches byte for byte' if same else 'DIFFERS'}")
        if not same:
            for i, (a, b) in enumerate(zip(text.splitlines(), stored.splitlines())):
                if a != b:
                    print(f"  first difference at line {i + 1}:\n    python: {a}\n    stored: {b}")
                    break
        ok &= same and not fails
    sys.exit(0 if ok else 1)
