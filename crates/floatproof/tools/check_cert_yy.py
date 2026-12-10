#!/usr/bin/env python3
"""Independent re-derivation of floatproof's yy certificates.

Shares no code with the Rust crate. The yy arithmetic (yyjson 0.13.0
f64_bin_to_dec / f32_bin_to_dec with their Schubfach fallback, and
yy_double.c's f64_bin_to_dec from c_numconv_benchmark bdacf33) is
transcribed again from the C sources with Python integers; the reference
(`shortest`) and the modular counting (`count`, `solutions`) are the ones of
tools/check_cert.py, which are themselves independent of the crate. The
derivation follows PROOF.md section 13; the script prints the certificate text
and compares it byte for byte with the stored files.

usage: check_cert_yy.py PROOFS_DIR [--jobs N]
"""
import os
import sys
from fractions import Fraction
from math import floor, ceil
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from check_cert import LIMIT, LIMIT_RESIDUES, RADIUS, shortest, count, solutions, spec, norm  # noqa: E402

M64 = (1 << 64) - 1
M32 = (1 << 32) - 1

# name: (F = bits of s_lo, sig bits, exp offset, max raw exp, kind)
TARGETS = {
    "yyjson_f32": (32, 23, 150, 254, "yyjson"),
    "yyjson_f64": (64, 52, 1075, 2046, "yyjson"),
    "yy_f64": (64, 52, 1075, 2046, "yy"),
}
ORDER = ("yyjson_f32", "yyjson_f64", "yy_f64")
HEADERS = {
    "yyjson_f64": "# floatproof certificate v1: yyjson 0.13.0 f64_bin_to_dec (yy fast path + Schubfach fallback)\n",
    "yyjson_f32": "# floatproof certificate v1: yyjson 0.13.0 f32_bin_to_dec (yy fast path + Schubfach fallback)\n",
    "yy_f64": "# floatproof certificate v1: yy_double.c f64_bin_to_dec (c_numconv_benchmark bdacf33, yy fast + full path)\n",
}


# ------------------------------------------------------------------ the C code
def table(e10):
    """pow10_sig_table entry for 10^e10: top 128 bits, rounded down, MSB set."""
    assert -343 <= e10 <= 324
    if e10 >= 0:
        p = 10 ** e10
        s = 128 - p.bit_length()
        v = p << s if s >= 0 else p >> -s
    else:
        p = 10 ** -e10
        s = 128 + p.bit_length()
        v = (1 << s) // p
        while v >= 1 << 128:
            s -= 1
            v = (1 << s) // p
    assert 1 << 127 <= v < 1 << 128
    return v >> 64, v & M64


def k_of(e, irregular):
    return (e * 315653 - (131237 if irregular else 0)) >> 20


def h_of(e, k):
    return e + ((-k * 217707) >> 16)


def fast_decide(F, mod, s_lo, half_ulp):
    """None (break) or ('T', up) or ('D', digit)."""
    mask = (1 << F) - 1
    c = (mod << (F - 4)) | (s_lo >> 4)
    if s_lo == 1 << (F - 1):
        return None
    w1 = s_lo >= 1 << (F - 1)
    if half_ulp == c:
        return None
    u0 = half_ulp >= c
    t0 = 10 << (F - 4)
    t1 = (c + half_ulp) & mask
    w0 = t1 >= t0
    if (t0 - t1) & mask <= 1:
        return None
    if u0 or w0:
        return ("T", w0)
    return ("D", mod + w1)


def yy_full_regular(mod, s_lo, half_ulp, even, k):
    """yy_double.c's full path, regular significand (sig_hi & 1 == mod & 1)."""
    c = (mod << 60) | (s_lo >> 4)
    t0 = 10 << 60
    t1 = (c + half_ulp) & M64
    round_u1 = s_lo >= 1 << 63
    if s_lo == 1 << 63:
        round_u1 = mod & 1 == 1
    round_d0 = half_ulp >= c
    if half_ulp == c:
        round_d0 = even
    round_u0 = (t1 >> 60) >= 10
    if (t0 - t1) & M64 <= 1 and (k == 0 or (t0 - t1) & M64 == 1):
        round_u0 = even
    if round_d0 or round_u0:
        return ("T", round_u0)
    return ("D", mod + round_u1)


class Fast:
    def __init__(self, name, e):
        F, sb, off, maxraw, kind = TARGETS[name]
        self.name, self.F, self.kind, self.e = name, F, kind, e
        self.k = k_of(e, False)
        self.h = h_of(e, self.k)
        assert 0 <= self.h <= 3
        self.hi, self.lo = table(-self.k)
        self.pow10 = (self.hi << 64) | self.lo
        if F == 32:
            self.half_ulp = (self.hi >> (36 - self.h)) & M32
            self.M, self.S = self.hi << (self.h + 1), 32
        else:
            self.half_ulp = self.hi >> (4 - self.h)
            self.M, self.S = self.pow10 << (self.h + 1), 64

    def product(self, sig):
        if self.F == 32:
            p = ((sig << (self.h + 1)) & M32) * self.hi
            return (p >> 64) & M32, (p >> 32) & M32
        q = ((sig << (self.h + 1)) * self.pow10) >> 64
        return q >> 64, q & M64


def rto128(hi, lo, cp):
    y = cp * hi + ((cp * lo) >> 64)
    return (y >> 64) | ((y & M64) > 1)


def rto64(u, cp):
    p = cp * u
    return ((p >> 64) & M32) | (((p >> 32) & M32) > 1)


def schubfach(name, sig_raw, exp_raw, sig, e):
    F = TARGETS[name][0]
    irregular = sig_raw == 0 and exp_raw > 1
    odd = sig & 1
    k = k_of(e, irregular)
    h = h_of(e, k) + 1
    hi, lo = table(-k)
    cl, cm, cr = 4 * sig - 2 + irregular, 4 * sig, 4 * sig + 2
    if F == 32:
        u = (hi + 1) & M64
        vbl, vb, vbr = (rto64(u, (c << h) & M32) for c in (cl, cm, cr))
    else:
        lo1 = (lo + 1) & M64
        vbl, vb, vbr = (rto128(hi, lo1, c << h) for c in (cl, cm, cr))
    lower, upper = vbl + odd, vbr - odd
    s = vb // 4
    if s >= 10:
        sp = s // 10
        u0 = lower <= 40 * sp
        w0 = upper >= 40 * sp + 40
        if u0 != w0:
            return sp * 10 + (10 if w0 else 0), k
    u1 = lower <= 4 * s
    w1 = upper >= 4 * s + 4
    mid = 4 * s + 2
    up = vb > mid or (vb == mid and s & 1 == 1)
    return s + (w1 if u1 != w1 else up), k


def yy_full(sig, e):
    irregular = sig == 1 << 52
    k = k_of(e, irregular)
    h = h_of(e, k)
    assert 0 <= h <= 4
    hi, lo = table(-k)
    q = ((sig << (h + 1)) * ((hi << 64) | lo)) >> 64
    sig_hi, sig_lo = q >> 64, q & M64
    one = sig_hi % 10
    ten = sig_hi - one
    half_ulp = hi >> (4 - h)
    if not irregular:
        d = yy_full_regular(one, sig_lo, half_ulp, sig % 2 == 0, k)
        return (ten + 10 * d[1] if d[0] == "T" else ten + d[1]), k
    c = (one << 60) | (sig_lo >> 4)
    t1 = (c + half_ulp) & M64
    gap = ((10 << 60) - t1) & M64
    round_u1 = sig_lo > 1 << 63
    if not (half_ulp // 2 >= (sig_lo >> 4)):
        round_u1 = True
    round_d0 = half_ulp // 2 >= c
    round_u0 = (t1 >> 60) >= 10
    if gap <= 1 and (k == 0 or gap == 1):
        round_u0 = sig % 2 == 0
    if round_d0 or round_u0:
        return ten + (10 if round_u0 else 0), k
    return sig_hi + round_u1, k


def to_decimal(name, bits):
    F, sb, off, maxraw, kind = TARGETS[name]
    sig_raw = bits & ((1 << sb) - 1)
    exp_raw = bits >> sb
    sig, e = (sig_raw | 1 << sb, exp_raw - off) if exp_raw else (sig_raw, 1 - off)
    if kind == "yyjson":
        if sig_raw:
            fp = Fast(name, e)
            r = run_fast(fp, sig)
            if r is not None:
                return r, fp.k
        return schubfach(name, sig_raw, exp_raw, sig, e)
    if sig != 1 << 52:
        fp = Fast(name, e)
        r = run_fast(fp, sig)
        if r is not None:
            return r, fp.k
    return yy_full(sig, e)


def run_fast(fp, sig):
    s_hi, s_lo = fp.product(sig)
    mod = s_hi % 10
    d = fast_decide(fp.F, mod, s_lo, fp.half_ulp)
    if d is None:
        return None
    return s_hi - mod + (10 * d[1] if d[0] == "T" else d[1])


def model_dec(name, bits):
    d, k = to_decimal(name, bits)
    if d == 0:
        return (0, 0), "zero"
    return norm(d, k), None


# -------------------------------------------------------------- certificate
def value_of(d, w):
    if d is None:
        return None
    return 10 * w + (10 * d[1] if d[0] == "T" else d[1])


def spec_value(x, delta, unit, even):
    o = spec(x, delta, unit, even)
    return 10 * o[1] if o[0] == "C" else o[1]


def fallback_state(fp, sig, N, D):
    """Schubfach's (vbl, vb, vbr) high parts above 40*(n-1) and sticky bits."""
    A, B = (64, 32) if fp.F == 32 else (128, 64)
    P = (fp.hi + 1) & M64 if fp.F == 32 else (fp.hi << 64) | ((fp.lo + 1) & M64)
    n = sig * N // D
    if n == 0:
        return None
    base = (40 * (n - 1)) << A
    out = []
    for c in (4 * sig - 2, 4 * sig, 4 * sig + 2):
        full = (c << (fp.h + 1)) * P
        if full < base:
            return None
        rel = full - base
        out.append((rel >> A, ((rel >> B) & ((1 << (A - B)) - 1)) > 1))
    return out


def section(args):
    name, raw, s_lo, s_hi, tag = args
    F, sb, off, maxraw, kind = TARGETS[name]
    sub = tag == "sub"
    unit = 10 << F
    e = raw - off
    fp = Fast(name, e)
    k, hu = fp.k, fp.half_ulp
    fails = []
    if not (Fraction(10) ** k <= Fraction(2) ** e < Fraction(10) ** (k + 1)):
        fails.append(f"raw {raw}: decimal exponent")
    word_ok = (s_hi << (fp.h + 1)) < (1 << (32 if F == 32 else 64)) and hu < 6 << (F - 4)
    r = Fraction(2) ** e / Fraction(10) ** (k + 1)
    N, D = r.numerator, r.denominator
    kappa = Fraction(N * unit, D) - Fraction(fp.M, 1 << fp.S)
    if not word_ok or s_hi * abs(kappa) >= 1:
        fails.append(f"raw {raw}: unbounded")
        return f"E {tag} e={e} k={k} h={fp.h} UNBOUNDED\n", fails, 0, 0, 0, 0
    knum = abs(N * unit * (1 << fp.S) - fp.M * D)
    margin = "exact" if knum == 0 else str((D << fp.S).bit_length() - (knum * s_hi).bit_length())
    if kappa < 0:
        margin += "(over)"
    delta = Fraction(N * unit, 2 * D)
    half = Fraction(1, 2)
    h16 = 16 * hu
    top = unit - h16
    cuts = {h16 - half, h16 + 16 - half, top - 16 - half, top - half, top + 16 - half}
    breaks = [(h16, h16 + 15), (top - 16, top + 15)]
    for j in range(1, 10):
        cuts.add((j << F) - half)
    for j in range(10):
        tie = (2 * j + 1) << (F - 1)
        cuts |= {tie - half, tie + half}
        breaks.append((tie, tie))
    cuts |= {delta, unit - delta, Fraction(0), Fraction(unit)}
    for j in range(10):
        cuts.add(Fraction((2 * j + 1) * unit, 20))
    cuts = sorted(cuts)

    spans = [(max(c - RADIUS, Fraction(0)), c + RADIUS) for c in cuts]
    spans += [(max(lo - half - RADIUS, Fraction(0)), hi + half + RADIUS) for lo, hi in breaks]
    spans.sort(key=lambda p: p[0])
    wins = []
    for lo, hi in spans:
        hi = min(hi, Fraction(unit))
        if wins and lo <= wins[-1][1]:
            wins[-1][1] = max(wins[-1][1], hi)
        else:
            wins.append([lo, hi])

    gaps = 0
    for ca, cb in zip(cuts, cuts[1:]):
        if max(cb - 2 * RADIUS, 0) <= ca:
            continue
        rep = floor(ca) + 2
        d = fast_decide(F, rep >> F, rep & ((1 << F) - 1), hu)
        if d is None:
            if not any(lo <= ca and cb <= hi for lo, hi in wins):
                fails.append(f"raw {raw}: uncovered fallback gap {rep:#x}")
            continue
        gaps += 1
        for even in (False, True):
            if value_of(d, 0) != spec_value(Fraction(rep), delta, unit, even):
                fails.append(f"raw {raw}: gap {rep:#x}")

    def bits_of(sig):
        return sig if sub else (raw << sb) | (sig - (1 << sb))

    def model_value(R, even, w):
        mod, s_lo_ = R >> F, R & ((1 << F) - 1)
        d = fast_decide(F, mod, s_lo_, hu)
        if d is not None:
            return value_of(d, w), "f"
        if kind == "yy":
            return value_of(yy_full_regular(mod, s_lo_, hu, even, k), w), "y"
        return None, "s"

    body = []
    sigs = classes = class_sigs = 0
    nm = N % D
    for lo, hi in wins:
        ylo = ceil(lo * D / unit)
        yhi = min(floor(hi * D / unit), D - 1)
        if ylo > yhi:
            continue
        cnt = count(nm, D, s_lo, s_hi, ylo, yhi)
        if cnt == 0:
            continue
        if cnt <= LIMIT:
            for sig in solutions(nm, D, s_lo, s_hi, ylo, yhi):
                want = shortest(sig, e)
                got, defect = model_dec(name, bits_of(sig))
                body.append(f"S {tag} {sig:#x} {want[0]}e{want[1]}")
                if got != want or defect:
                    fails.append(f"raw {raw} sig {sig:#x}: {got} vs {want}")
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
            x = Fraction(y * unit, D)
            ends = [x - first * kappa, x - last * kappa]
            vlo, vhi = floor(min(ends)), floor(max(ends))
            assert vhi - vlo <= 2
            tags = []
            for odd in pars:
                so = spec(x, delta, unit, not odd)
                sv = spec_value(x, delta, unit, not odd)
                paths = ""
                for v in range(vlo, vhi + 1):
                    w, R = divmod(v, unit)
                    mv, path = model_value(R, not odd, w)
                    if path not in paths:
                        paths += path
                    if mv is not None and mv != sv:
                        fails.append(f"raw {raw}: class y={y} odd={odd}")
                rep = first if first % 2 == odd else first + D
                if "s" in paths:
                    rep_last = last if last % 2 == odd else last - D
                    st = [fallback_state(fp, sg, N, D) for sg in (rep, rep_last)]
                    if st[0] is None or st[0] != st[1]:
                        fails.append(f"raw {raw}: class y={y} Schubfach state not constant")
                    for sg in (rep, rep_last):
                        got, kk = schubfach(name, bits_of(sg) & ((1 << sb) - 1), 0 if sub else raw, sg, e)
                        if kk != k or got - 10 * (sg * N // D) != sv:
                            fails.append(f"raw {raw}: class y={y} Schubfach at {sg:#x}")
                n = rep * N // D
                if norm(10 * n + sv, k) != shortest(rep, e):
                    fails.append(f"raw {raw}: structural spec at {rep:#x}")
                tags.append(f" {'odd' if odd else 'even'}:{so[0]}{so[1]}/{paths}")
            body.append(f"K {tag} y={y:x} first={first:x} count={n_cls}{''.join(tags)}")
            classes += 1
            class_sigs += n_cls

    head = (f"E {tag} e={e} k={k} h={fp.h} pow10={fp.pow10:032x} half_ulp={hu:#x} margin={margin} "
            f"cuts={len(cuts)} gaps={gaps} windows={len(wins)} sigs={sigs} classes={classes} class_sigs={class_sigs}\n")
    return head + "".join(l + "\n" for l in body), fails, sigs, classes, class_sigs, gaps


def plan_of(name):
    F, sb, off, maxraw, kind = TARGETS[name]
    return [(name, 1, 1, (1 << sb) - 1, "sub")] + [(name, r, (1 << sb) + 1, (1 << (sb + 1)) - 1, str(r)) for r in range(1, maxraw + 1)]


def power_of_two(arg):
    name, raw = arg
    F, sb, off, maxraw, kind = TARGETS[name]
    want = shortest(1 << sb, raw - off, raw > 1)
    got, defect = model_dec(name, raw << sb)
    return want, got != want or defect


def assemble(name, parts, powers):
    F, sb, off, maxraw, kind = TARGETS[name]
    text = HEADERS[name] + (
        "# Derived by `floatproof yy-cert gen`; re-derived by `floatproof yy-cert check` and\n"
        "# independently by tools/check_cert_yy.py. Line kinds (see PROOF.md section 13):\n"
        "#   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n"
        "#   S tag sig digits'e'exp   a significand near a decision cut or fallback region, checked one by one\n"
        "#   K tag y= first= count= ...  a residue class settled together (/f fast path, /s Schubfach, /y yy full path)\n"
        "#   I raw digits'e'exp   the power of two 2^(raw-offset)\n")
    fails, sigs, classes, class_sigs, gaps = [], 0, 0, 0, 0
    for t, f, s, c, cs, g in parts:
        text += t
        fails += f
        sigs += s
        classes += c
        class_sigs += cs
        gaps += g
    for raw, (want, bad) in enumerate(powers, start=1):
        text += f"I {raw} {want[0]}e{want[1]}\n"
        if bad:
            fails.append(f"power of two raw {raw}")
    summary = (f"{name}: {len(parts)} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, "
               f"{classes} residue classes covering {class_sigs} significands, {maxraw} powers of two, {len(fails)} failures")
    text += f"T {summary}\n"
    return text, fails, summary


def derive_all(names, jobs):
    """All targets' sections and powers of two go through one worker pool."""
    plans = {n: plan_of(n) for n in names}
    pows = {n: [(n, raw) for raw in range(1, TARGETS[n][3] + 1)] for n in names}
    with Pool(jobs) as pool:
        sec = {n: pool.map_async(section, plans[n], chunksize=4) for n in names}
        pw = {n: pool.map_async(power_of_two, pows[n], chunksize=64) for n in names}
        return {n: assemble(n, sec[n].get(), pw[n].get()) for n in names}


if __name__ == "__main__":
    d = sys.argv[1] if len(sys.argv) > 1 else "proofs"
    jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 4
    ok = True
    derived = derive_all(ORDER, jobs)
    for name in ORDER:
        text, fails, summary = derived[name]
        fn = f"{name}.cert"
        stored = open(f"{d}/{fn}").read()
        same = text == stored
        for f in fails[:10]:
            print("  FAIL", f)
        print(f"check_cert_yy.py {summary}; {fn} {'matches byte for byte' if same else 'DIFFERS'}")
        if not same:
            for i, (a, b) in enumerate(zip(text.splitlines(), stored.splitlines())):
                if a != b:
                    print(f"  first difference at line {i + 1}:\n    python: {a}\n    stored: {b}")
                    break
        ok &= same and not fails
    sys.exit(0 if ok else 1)
