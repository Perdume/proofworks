#!/usr/bin/env python3
"""Independent re-derivation of the SwiftDtoa binary64 certificate.

Shares no code with the Rust crate. The power-of-ten tables are read from the
pinned SwiftDtoa.cpp (swift-6.2.4-RELEASE) directly, the binary64 routine
`swift_dtoa_optimal_binary64_p` is transcribed again from that file with
Python integers, modular counting uses its own floor_sum and its own
first-hit search (Euclid descent instead of the crate's bisection), and the
check of Theorem A (round trip + shortest) uses exact integer cross products.
The derivation follows SWIFTDTOA.md; the script prints the certificate
text and compares it byte for byte with proofs/swiftdtoa_f64.cert.

The 16,777,215 subnormals below 2^24 that the Rust gate checks one by one are
checked here on every 997th significand (plus both ends); every other line is
re-derived in full.

usage: check_swiftdtoa.py PROOFS_DIR [--jobs N] [--stride S]
  --stride S   re-derive only the exponents divisible by S (and compare only
               those lines); the full check is --stride 1 (the default)
"""
import hashlib
import os
import re
import sys
from multiprocessing import Pool

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "..", "..", "..", "research", "floatproof", "swiftdtoa", "vendor", "swift-6.2.4", "SwiftDtoa.cpp")
PIN = "1cdf7d33001fd05a5f98f63b78fe4c7140176c69f3615f293e484b1c4d5f3e41"

LIMIT = 256
LIMIT_RESIDUES = 64
F_APPROX = 256
EXACT_BITS = 128
SUB_BRUTE = 1 << 24
SAMPLE = 997
M64 = (1 << 64) - 1
M128 = (1 << 128) - 1


def load_tables():
    data = open(SRC, "rb").read()
    got = hashlib.sha256(data).hexdigest()
    if got != PIN:
        sys.exit(f"{SRC}: sha256 {got} is not the pinned {PIN}")
    src = re.sub(r"//[^\n]*", "", data.decode())

    def table(name):
        m = re.search(r"static const uint64_t " + name + r"\[[^\]]*\]\s*=\s*\{(.*?)\};", src, re.S)
        return [int(x, 16) for x in re.findall(r"0x([0-9a-fA-F]+)", m.group(1))]

    return table("powersOf10_Exact128"), table("powersOf10_Binary64")


EXACT, BIN64 = load_tables()


# ------------------------------------------------- SwiftDtoa.cpp, binary64
def bexp10(p):  # binaryExponentFor10ToThe
    return ((p * 55732705) >> 24) + 1


def dexp2(e):  # decimalExponentFor2ToThe
    return (e * 20201781) >> 26


def mul_down(lhs, rhs):  # multiply128x64RoundingDown
    return ((lhs >> 64) * rhs + (((lhs & M64) * rhs) >> 64)) & M128


def mul_up(lhs, rhs):  # multiply128x64RoundingUp
    return ((lhs >> 64) * rhs + (((lhs & M64) * rhs + M64) >> 64)) & M128


def pow10_interval(p, m=0):  # intervalContainingPowerOf10_Binary64
    if 0 <= p <= 55:
        v = (EXACT[2 * p + 1] << 64) | EXACT[2 * p]
        return v, v, bexp10(p)
    index = p + 400
    main = index // 28
    base = (BIN64[2 * main + 1] << 64) | BIN64[2 * main]
    extra = index - main * 28
    e = bexp10(p - extra)
    if extra == 0:
        return base, base if m == 1 else (base + 1) & M128, e
    e += bexp10(extra)
    lower = mul_down(base, EXACT[2 * extra + 1])
    return lower, lower if m == 1 else (lower + 2) & M128, e


def swift_dtoa64(bits, swift=False):
    """(digits, exponent) of the decimal the C routine writes, or an error."""
    expo = (bits >> 52) & 0x7FF
    sigp = bits & ((1 << 52) - 1)
    boundary = sigp == 0
    if expo == 0:
        be, sig = 1 - 1022, sigp << 11
    else:
        be, sig = expo - 1022, (sigp + (1 << 52)) << 11
    half = 1 << 10
    upper = sig + half
    lower = sig - ((half >> 1) if boundary else half)
    b10 = dexp2(be)
    pd, pu, pe = pow10_interval(-b10 + 6)
    sh = 32 - (be + pe)
    if not 0 <= sh < 64:
        return "shift"
    bias = (1 << sh) - 1
    if sigp & 1:
        u = mul_down(pd, upper) >> sh
        s = mul_up(pu, lower) + bias
        l = (s & M128) >> sh
    else:
        s = mul_up(pu, upper) + bias
        u = (s & M128) >> sh
        l = mul_down(pd, lower) >> sh
    if s > M128:
        return "wrap"
    while u < (1000000 << 96):
        b10 -= 1
        l, u = l * 10, u * 10
        if u > M128 or l > M128:
            return "wrap"
    t = u
    delta = u - l
    d8 = t >> 96
    t &= (1 << 96) - 1
    out = []
    if delta >= t:
        uh = u >> 64
        lh = (l >> 64) + (1 if l & M64 else 0)
        th = (uh + 2 * lh) // 3 if (boundary and not swift) else (uh + lh) // 2
        u0 = uh >> 32
        l0 = (lh >> 32) + (1 if lh & 0xFFFFFFFF else 0)
        t0 = th >> 32
        nd = 8
        u1, l1 = u0 // 10, (l0 + 9) // 10
        tz = t == 0
        dropped = (((th * 10) & M64) >> 32) % 10
        while u1 >= l1 and u1 != 0:
            u0, l0 = u1, l1
            tz = tz and dropped == 0
            dropped = t0 % 10
            t0 //= 10
            nd -= 1
            u1, l1 = u0 // 10, (l0 + 9) // 10
        if dropped > 5 or (dropped == 5 and not tz):
            t0 += 1
        elif dropped == 5 and tz:
            t0 = (t0 + 1) & ~1
        if t0 >= 10 ** (nd - 1):
            return "carry"
        out = [ord("0") + int(ch) for ch in str(t0).rjust(nd, "0")]
    else:
        if d8 >= 10 ** 7:
            return "eight integer digits"
        out = [ord("0") + int(ch) for ch in str(d8).rjust(8, "0")]
        d0, t0 = delta * 10 ** 8, t * 10 ** 8
        bulk = t0 >> 96
        t0 &= (1 << 96) - 1
        if d0 < t0:
            out += [ord("0") + int(ch) for ch in str(bulk).rjust(8, "0")]
            t, delta = t0, d0
        while delta < t:
            delta, t = delta * 10, t * 10
            out.append(ord("0") + (t >> 96))
            t &= (1 << 96) - 1
        dh, tt = delta >> 36, t >> 36
        one = 1 << 60
        if dh >= tt + one:
            skew = (dh - dh // 3 - tt) if boundary else (dh // 2 - tt)
            skew &= M64
            if skew & (one - 1) == one >> 1:
                out[-1] = ((out[-1] - (skew >> 60)) & 0xFF) & ~1
            else:
                out[-1] = (out[-1] - (((skew + (one >> 1)) & M64) >> 60)) & 0xFF
    if out[0] != ord("0") or any(not 48 <= b <= 57 for b in out):
        return "not a decimal"
    digits = int(bytes(out[1:]).decode())
    e = b10 + 1 - (len(out) - 1)
    if digits == 0:
        return "zero"
    while digits % 10 == 0:
        digits //= 10
        e += 1
    return digits, e


# --------------------------------------------------------- Theorem A check
def k_of(q):
    k = (q * 30103) // 100000
    while not lt_pow(k, q):  # 10^k > 2^q
        k -= 1
    while lt_pow(k + 1, q):  # 10^(k+1) <= 2^q
        k += 1
    return k


def lt_pow(k, q):
    """10^k <= 2^q."""
    a, b = 1, 1
    if k >= 0:
        a = 10 ** k
    else:
        b = 10 ** (-k)
    if q >= 0:
        b <<= q
    else:
        a <<= -q
    return a <= b


def member(c, q, asym, d, e):
    num, den = d, 1
    if e >= 0:
        num *= 10 ** e
    else:
        den = 10 ** (-e)
    if q <= 2:
        num <<= 2 - q
    else:
        den <<= q - 2
    lo = (4 * c - (1 if asym else 2)) * den
    hi = (4 * c + 2) * den
    return lo < num < hi if c & 1 else lo <= num <= hi


def theorem_a(c, q, k, asym, N, D, dec):
    if isinstance(dec, str):
        return dec
    d, e = dec
    if not member(c, q, asym, d, e):
        return "outside the rounding interval"
    need = k - 1
    for m, f in ((k + 1, 1), (k, 10), (k - 1, 100)):
        n = c * N * f // D
        if (n and member(c, q, asym, n, m)) or member(c, q, asym, n + 1, m):
            need = m
            break
    return None if e >= need else "not shortest"


def ratio25(a2, a5):
    n = d = 1
    if a2 >= 0:
        n <<= a2
    else:
        d <<= -a2
    if a5 >= 0:
        n *= 5 ** a5
    else:
        d *= 5 ** (-a5)
    return n, d


# ------------------------------------------------------ modular counting
def floor_sum(n, m, a, b):
    """sum_{i<n} floor((a*i + b)/m), a, b >= 0."""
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
    if x0 > x1:
        return 0
    n = x1 - x0 + 1
    a %= m
    b = a * x0
    return floor_sum(n, m, a, b + m - lo) - floor_sum(n, m, a, b + m - 1 - hi)


def first_mul(a, m, lo, hi):
    """Smallest x >= 0 with lo <= a*x mod m <= hi (0 <= lo <= hi < m)."""
    a %= m
    if lo == 0:
        return 0
    if a == 0:
        return None
    x = -(-lo // a)
    if a * x <= hi:
        return x
    y = first_mul(m % a, a, (-hi) % a, (-lo) % a)
    if y is None:
        return None
    return -(-(m * y + lo) // a)


def first_affine(a, b, m, lo, hi):
    if lo <= b <= hi:
        return 0
    if b < lo:
        return first_mul(a, m, lo - b, hi - b)
    return first_mul(a, m, lo + m - b, hi + m - b)


def first_parity(a, m, x0, x1, lo, hi, odd):
    s0 = x0 if x0 % 2 == odd else x0 + 1
    if s0 > x1:
        return None
    am = a % m
    t = first_affine(2 * am % m, am * s0 % m, m, lo, hi)
    if t is None or t > (x1 - s0) >> 1:
        return None
    return s0 + 2 * t


def all_in(a, m, x0, x1, lo, hi):
    out, x = [], x0
    am = a % m
    while x <= x1:
        t = first_affine(am, am * x % m, m, lo, hi)
        if t is None or x + t > x1:
            break
        out.append(x + t)
        x += t + 1
    return out


def pieces(lo, hi, m):
    out = []
    for j in range(3):
        a, b = max(lo, m * j), min(hi, m * (j + 1) - 1)
        if a <= b:
            out.append((a - m * j, b - m * j))
    return out


def fnv(h, s):
    for ch in s.encode():
        h ^= ch
        h = (h * 0x100000001B3) & M64
    return h


def tag(dec):
    return f"{dec[0]}e{dec[1]}"


# ------------------------------------------------------------ one section
def section(expo):
    q = -1074 if expo == 0 else expo - 1075
    be = -1021 if expo == 0 else expo - 1022
    c_lo, c_hi = (SUB_BRUTE, (1 << 52) - 1) if expo == 0 else ((1 << 52) + 1, (1 << 53) - 1)
    k = k_of(q)
    N, D = ratio25(q - k - 1, -(k + 1))
    b0 = dexp2(be)
    p = 6 - b0
    pd, pu, pe = pow10_interval(p)
    s = 32 - (be + pe)
    why = []

    def cmp10(a, e2):  # sign of a*2^e2 - 10^p
        l, r = a, 1
        if e2 >= 0:
            l <<= e2
        else:
            r <<= -e2
        if p >= 0:
            r *= 10 ** p
        else:
            l *= 10 ** (-p)
        return (l > r) - (l < r)

    if cmp10(pd, pe - 128) > 0 or cmp10(pu, pe - 128) < 0 or pu < pd or pu - pd > 2:
        why.append("power interval")
    if not 0 <= s < 64:
        return [f"U {expo} shift {s}"], 0, 0, 0
    half = lambda c: (c << 11) + (1 << 10)
    up1 = -(-(pu * half(c_hi)) // (1 << 64))
    u_max = -(-up1 // (1 << s))
    if u_max >= (10 ** 7) << 96 or up1 + (1 << s) - 1 >= 1 << 128:
        why.append("upper bound")
    u_min = (pd * half(c_lo)) >> (64 + s)
    norm = (10 ** 6) << 96

    def zc(u):
        z = 0
        while u < norm and z < 400:
            u *= 10
            z += 1
        return z

    z0, z1 = zc(u_max), zc(u_min)
    if u_min == 0:
        why.append("lower bound")
    if -p - z1 < k + 1:
        why.append("scale")
    # 2^q/10^k == 1 or >= 1 + 2^-20; 2^q/10^(k+1) <= 1 - 2^-20
    tq_n, tq_d = (1 << q, 1) if q >= 0 else (1, 1 << -q)
    tk_n, tk_d = (10 ** k, 1) if k >= 0 else (1, 10 ** (-k))
    eq = tq_n * tk_d == tk_n * tq_d
    ge = (tq_n << 20) * tk_d >= tk_n * tq_d * ((1 << 20) + 1)
    if not (eq or ge):
        why.append("width near 10^k")
    t1_n, t1_d = (10 ** (k + 1), 1) if k + 1 >= 0 else (1, 10 ** (-k - 1))
    if (tq_n << 20) * t1_d > t1_n * tq_d * ((1 << 20) - 1):
        why.append("width near 10^(k+1)")
    # first examined scale at most 3/4 wide; radius at most 2^-60
    e = p + z1
    l, r = 4, 3
    if q >= 0:
        l <<= q
    else:
        r <<= -q
    if e >= 0:
        l *= 10 ** e
    else:
        r *= 10 ** (-e)
    if l > r:
        why.append("first scale too wide")
    e = -p - k - 1
    l, r = 3 << 60, 1 << 96
    if e >= 0:
        l *= 10 ** e
    else:
        r *= 10 ** (-e)
    if l > r:
        why.append("radius")
    tz = (pd & -pd).bit_length() - 1
    exact = 0 <= p <= 55 and pd == pu and tz + 10 >= 64 + s
    if why:
        return [f"U {expo} {','.join(why)}"], 0, 0, 0
    e10 = -p - k - 1
    if e10 >= 0:
        rnum, rden = 60 * D * 10 ** e10, 1 << 96
    else:
        rnum, rden = 60 * D, (1 << 96) * 10 ** (-e10)
    d20 = 20 * D
    modp = d20 * rden
    per = 20 * rden
    approx = D.bit_length() > EXACT_BITS
    if approx:
        amul, amod = (N << F_APPROX) // D, 1 << F_APPROX
    else:
        amul, amod = N, D
    err = 1 << 64
    cuts = sorted({(2 * j * D + 10 * N) % d20 for j in range(10)} | {(2 * j * D + d20 - 10 * N) % d20 for j in range(10)})

    def to_pieces(plo, phi, inner):
        if plo > phi:
            return []
        if approx:
            l, h = plo << F_APPROX, phi << F_APPROX
            if inner:
                a, b = -(-l // modp), h // modp
                if b < a + err:
                    return []
                ilo, ihi = a, b - err
            else:
                ilo, ihi = l // modp - err, h // modp
        else:
            ilo, ihi = -(-plo // per), phi // per
        if ilo > ihi:
            return []
        return pieces(ilo, ihi, amod)

    points, classes, fail = set(), set(), None
    for a in cuts:
        centre = a * rden + modp
        for lo, hi in to_pieces(centre - rnum, centre + rnum, False):
            cnt = count(amul, amod, c_lo, c_hi, lo, hi)
            if cnt == 0:
                continue
            if cnt <= LIMIT:
                points.update(all_in(amul, amod, c_lo, c_hi, lo, hi))
            elif not approx and hi - lo < LIMIT_RESIDUES:
                for t in range(lo, hi + 1):
                    for odd in (0, 1):
                        c = first_parity(amul, amod, c_lo, c_hi, t, t, odd)
                        if c is not None:
                            if 20 * t != a:
                                fail = f"U {expo} near-miss cluster"
                            classes.add((t, odd, c))
            else:
                fail = f"U {expo} cluster"
    if fail:
        return [fail], 0, 0, 0
    h, reps = 0xCBF29CE484222325, 0
    for i, a in enumerate(cuts):
        nxt = cuts[i + 1] if i + 1 < len(cuts) else cuts[0] + d20
        plo = a * rden + rnum + 1 + modp
        phi = nxt * rden + modp - rnum - 1
        for lo, hi in to_pieces(plo, phi, True):
            for odd in (0, 1):
                c = first_parity(amul, amod, c_lo, c_hi, lo, hi, odd)
                if c is None:
                    continue
                reps += 1
                dec = swift_dtoa64((expo << 52) | (c & ((1 << 52) - 1)))
                bad = theorem_a(c, q, k, False, N, D, dec)
                if bad:
                    return [f"U {expo} gap {c:x} {bad}"], 0, 0, 0
                h = fnv(h, f"{c:x}:{tag(dec)};")
    lines = [
        f"E {expo} q={q} k={k} p={p} s={s} z={z0}..{z1} exact={int(exact)} mode={'a' if approx else 'x'} "
        f"D={D.bit_length()} cuts={len(cuts)} pts={len(points)} cls={len(classes)} reps={reps} h={h:016x}"
    ]
    for c in sorted(points):
        dec = swift_dtoa64((expo << 52) | (c & ((1 << 52) - 1)))
        bad = theorem_a(c, q, k, False, N, D, dec)
        lines.append(f"U {expo} point {c:x} {bad}" if bad else f"S {c:x} {tag(dec)}")
    for t, odd, c in sorted(classes):
        dec = swift_dtoa64((expo << 52) | (c & ((1 << 52) - 1)))
        bad = theorem_a(c, q, k, False, N, D, dec)
        lines.append(f"U {expo} class {t} {c:x} {bad}" if bad else f"K {t} {odd} {c:x} {tag(dec)}")
    if expo == 0:
        Ns, Ds = N, D
        sample = list(range(1, SUB_BRUTE, SAMPLE)) + [SUB_BRUTE - 1]
        bad = None
        for c in sample:
            r = theorem_a(c, q, k, False, Ns, Ds, swift_dtoa64(c))
            if r:
                bad = f"U 0 B {c:x} {r}"
                break
        lines.append(bad or f"B 0 1..{SUB_BRUTE - 1} ok")
    else:
        c = 1 << 52
        line = f"I {expo}"
        for swift in (False, True):
            dec = swift_dtoa64(expo << 52, swift)
            bad = theorem_a(c, q, k, expo >= 2, N, D, dec)
            if bad:
                line = f"U {expo} boundary I {expo} {bad}"
                break
            line += " " + tag(dec)
        lines.append(line)
    return lines, len(points), len(classes), reps


def main():
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    jobs, stride = os.cpu_count() or 4, 1
    if "--jobs" in args:
        jobs = int(args[args.index("--jobs") + 1])
    if "--stride" in args:
        stride = int(args[args.index("--stride") + 1])
    path = os.path.join(args[0], "swiftdtoa_f64.cert")
    stored = open(path).read().splitlines()
    exps = [e for e in range(0, 2047) if e % stride == 0]
    with Pool(jobs) as pool:
        results = pool.map(section, exps, chunksize=4)
    # stored lines grouped by section: an E/U line starts a section, I/B ends it
    groups, cur = {}, None
    for line in stored:
        if line.startswith("#") or line.startswith("T "):
            continue
        if line.startswith("E ") or (line.startswith("U ") and cur is None):
            cur = int(line.split()[1])
            groups[cur] = []
        groups[cur].append(line)
        if line.startswith("I ") or line.startswith("B "):
            cur = None
    bad = 0
    tot = [0, 0, 0]
    for e, (lines, *t) in zip(exps, results):
        for j in range(3):
            tot[j] += t[j]
        if groups.get(e) != lines:
            bad += 1
            if bad <= 5:
                print(f"exponent {e}: python and stored lines differ")
                for a, b in zip(lines, groups.get(e, [])):
                    if a != b:
                        print(f"    python: {a}\n    stored: {b}")
                        break
    if stride == 1:
        want = f"T exponents=2047 points={tot[0]} classes={tot[1]} reps={tot[2]} unclosed=0"
        if stored[-1] != want:
            print(f"summary differs:\n    python: {want}\n    stored: {stored[-1]}")
            bad += 1
    if bad:
        print(f"check_swiftdtoa: {bad} exponents differ")
        sys.exit(1)
    print(
        f"check_swiftdtoa: {len(exps)} of 2047 binary64 exponents re-derived byte for byte "
        f"(points={tot[0]} classes={tot[1]} reps={tot[2]}; subnormals below 2^24 sampled every {SAMPLE})"
    )


if __name__ == "__main__":
    main()
