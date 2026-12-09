#!/usr/bin/env python3
"""Independent re-derivation of proofs/sqlite_f64.cert (SQLITE.md).

Own transcription of SQLite 3.55.0's powerOfTen, sqlite3Fp2Convert10,
sqlite3Fp10Convert2, sqlite3FpDecode, the %!.17g branch of
sqlite3_str_vappendf and sqlite3AtoF (from sqlite3.c, not from the Rust
model), exact arithmetic with fractions.Fraction, and its own floor_sum. Prints
the certificate text and compares it byte for byte with the stored file.

usage: python3 -I tools/check_sqlite.py [proofs-dir]   (from crates/floatproof)
"""
import os
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "data", "sqlite_pow10.txt")
FIRST, LAST = -348, 347
M64 = (1 << 64) - 1
MARGIN = 38


def load_tables():
    base, scale, lo = {}, {}, {}
    for line in open(DATA):
        if line.startswith("#") or not line.strip():
            continue
        f = line.split()
        if f[0] == "aBase":
            base[int(f[1])] = int(f[2], 16)
        elif f[0] == "aScale":
            scale[int(f[1])] = int(f[2], 16)
        elif f[0] == "aScaleLo":
            lo[int(f[1])] = int(f[2], 16)
        elif f[0] == "const":
            want = {"POWERSOF10_FIRST": FIRST, "POWERSOF10_LAST": LAST, "pwr10to2": 108853, "pwr2to10": 78913}
            assert int(f[2]) == want[f[1]], f
    return [base[i] for i in range(27)], [scale[i] for i in range(26)], [lo[i] for i in range(26)]


BASE, SCALE, SCALE_LO = load_tables()


def c_div(a, b):
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b >= 0) else -q


def pwr10to2(p):
    return (p * 108853) >> 15


def pwr2to10(p):
    return (p * 78913) >> 18


def power_of_ten(p):
    """powerOfTen(p, &lo) -> (hi64, lo32)."""
    assert FIRST <= p <= LAST
    if p < 0:
        if p == -1:
            return SCALE[13], SCALE_LO[13]
        g = c_div(p, 27)
        n = p - 27 * g
        if n:
            g -= 1
            n += 27
    elif p < 27:
        return BASE[p], 0
    else:
        g, n = p // 27, p % 27
    s = SCALE[g + 13]
    if n == 0:
        return s, SCALE_LO[g + 13]
    a = s * (1 << 32) + SCALE_LO[g + 13]  # 96-bit A
    prod = a * BASE[n]  # 160 bits
    x = prod >> 96
    lo = (prod >> 64) & 0xFFFFFFFF
    if x >> 63 == 0:
        x = ((x << 1) | ((lo >> 31) & 1)) & M64
        lo = ((lo << 1) | 1) & 0xFFFFFFFF
    return x, lo


def scaler(p):
    h, l = power_of_ten(p)
    if l:
        h = (h + 1) & M64
        l = (~l) & 0xFFFFFFFF
    return h, l


def shape(p, b):
    """(path, e, s) of sqlite3Fp10Convert2 for a b-bit d."""
    if p < FIRST:
        return "zero", 0, 0
    if p > LAST:
        return "inf", 0, 0
    lp = pwr10to2(p)
    e = 53 - b - lp
    path = "normal"
    if e > 1074:
        if e >= 1130:
            return "zero", e, 0
        e, path = 1074, "capped"
    return path, e, -(e - (64 - b) + lp + 3)


def convert2(d, p):
    """sqlite3Fp10Convert2(d, p) -> bits."""
    b = d.bit_length()
    path, e, s = shape(p, b)
    if path == "zero":
        return 0
    if path == "inf":
        return 0x7FF0000000000000
    ph, pl = scaler(p)
    x = (d << (64 - b)) & M64
    prod = x * ph
    hi, lo = prod >> 64, prod & M64
    mid1 = lo >> 32
    sticky = 1
    if hi & ((1 << s) - 1) == 0:
        mid2 = ((x * (pl << 32)) >> 64) >> 32
        sticky = 1 if ((mid1 - mid2) & 0xFFFFFFFF) > 1 else 0
        if mid1 < mid2:
            hi -= 1
    u = (hi >> s) | sticky
    if u >= (1 << 55) - 2:
        u = (u >> 1) | (u & 1)
        e -= 1
    m = (u + 1 + ((u >> 2) & 1)) >> 2
    if e <= -972:
        return 0x7FF0000000000000
    if m & (1 << 52):
        m = (m & ~(1 << 52)) | ((1075 - e) << 52)
    return m


def bits_value(bits):
    raw = (bits >> 52) & 0x7FF
    f = bits & ((1 << 52) - 1)
    if raw == 0:
        return F(f, 1 << 1074)
    return F(f | 1 << 52) * F(2) ** (raw - 1075)


def fp2convert10(m, e, n):
    p = n - 1 - pwr2to10(e + 63)
    h = (m * power_of_ten(p)[0]) >> 64
    sh = -(e + pwr10to2(p) + 1)
    assert 1 <= sh <= 63
    if n == 18:
        h >>= sh - 1
        d = (h + ((h << 1) & 2)) >> 1
    else:
        d = h >> sh
    return d, -p


def fp_decode(bits, iround, mxround):
    """sqlite3FpDecode for a positive finite nonzero double -> (digits str, iDP)."""
    raw = (bits >> 52) & 0x7FF
    v = bits & ((1 << 52) - 1)
    r = bits_value(bits)
    if raw == 0:
        nn = 64 - v.bit_length()
        v <<= nn
        e = -1074 - nn
    else:
        v = (v << 11) | (1 << 63)
        e = raw - 1086
    d, exp = fp2convert10(v, e, 18 if (iround <= 0 or iround >= 16) else iround + 3)
    z = list(str(d))
    n = len(z)
    idp = n + exp
    assert iround > 0
    if iround < n or n > mxround:
        if iround > mxround:
            iround = mxround
        if iround == 17:
            if z[15] == "9" and z[14] == "9":
                jj = 14
                while jj > 0 and z[jj - 1] == "9":
                    jj -= 1
                v2 = 1 if jj == 0 else int("".join(z[:jj])) + 1
                if bits_value(convert2(v2, exp + n - jj)) == r:
                    iround = jj + 1
            elif idp >= n or (z[15] == "0" and z[14] == "0" and z[13] == "0"):
                jj = 13
                while z[jj - 1] == "0":
                    jj -= 1
                v2 = int("".join(z[:jj]))
                if bits_value(convert2(v2, exp + n - jj)) == r:
                    iround = jj + 1
        n = iround
        if z[iround] >= "5":
            j = iround - 1
            while True:
                z[j] = chr(ord(z[j]) + 1)
                if z[j] <= "9":
                    break
                z[j] = "0"
                if j == 0:
                    z.insert(0, "1")
                    n += 1
                    idp += 1
                    break
                j -= 1
    z = z[:n]
    while z[-1] == "0":
        z.pop()
    return "".join(z), idp


def format_g(digits, idp, neg, precision=17):
    """The %!.*g text of a decode (etGENERIC, '!' flag)."""
    out = "-" if neg else ""
    exp = idp - 1
    precision -= 1
    etexp = exp < -4 or exp > precision
    if not etexp:
        precision -= exp
    e2 = 0 if etexp else idp - 1
    sn = len(digits)
    j = 0
    if e2 < 0:
        out += "0"
    else:
        j = min(e2 + 1, sn)
        out += digits[:j]
        e2 -= j
        if e2 >= 0:
            out += "0" * (e2 + 1)
            e2 = -1
    out += "."  # flag_dp: the '!' flag
    if e2 < -1 and precision > 0:
        nn = min(-1 - e2, precision)
        out += "0" * nn
        precision -= nn
    if precision > 0:
        nn = min(sn - j, precision)
        if nn > 0:
            out += digits[j:j + nn]
    out = out.rstrip("0")
    if out.endswith("."):
        out += "0"
    if etexp:
        x = idp - 1
        out += "e" + ("-" if x < 0 else "+")
        x = abs(x)
        if x >= 100:
            out += str(x // 100)
            x %= 100
        out += str(x // 10) + str(x % 10)
    return out


def real_to_text(bits):
    neg = bits >> 63
    b = bits & ~(1 << 63)
    if b == 0:
        return "0.0"
    digits, idp = fp_decode(b, 17, 20)
    return format_g(digits, idp, neg)


def atof(z):
    """sqlite3AtoF -> (rc, bits, call) for the strings this checker builds."""
    i, n = 0, len(z)
    ch = lambda k: z[k] if k < n else "\0"
    neg = False
    while ch(i) in " \t\n\v\f\r":
        i += 1
    s, d, state = 0, 0, 0
    if ch(i) in "+-":
        neg = ch(i) == "-"
        i += 1
    if ch(i).isdigit():
        state = 1
        while ch(i).isdigit():
            if s >= (M64 - 9) // 10:
                state = 9
                while ch(i).isdigit():
                    i += 1
                    d += 1
                break
            s = s * 10 + int(ch(i))
            i += 1
    if ch(i) == ".":
        i += 1
        if ch(i).isdigit():
            state |= 1
            while ch(i).isdigit():
                if s < (M64 - 9) // 10:
                    s = s * 10 + int(ch(i))
                    d -= 1
                else:
                    state = 11
                i += 1
        elif state == 0:
            return 0, 0, None
        state |= 2
    elif state == 0:
        return 0, 0, None
    if ch(i) in "eE":
        i += 1
        esign = 1
        if ch(i) == "-":
            esign = -1
            i += 1
        elif ch(i) == "+":
            i += 1
        if ch(i).isdigit():
            ex = 0
            state |= 2
            while ch(i).isdigit():
                ex = ex * 10 + int(ch(i))
                i += 1
            d += esign * ex
        else:
            i -= 1
    if s == 0:
        bits, call = 0, None
        state |= 4
    else:
        bits, call = convert2(s, d), (s, d)
    if neg:
        bits |= 1 << 63
    rc = state if i == n else -16 | state
    return rc, bits, call


def fl(q, k):
    return str((q * 2**k).__floor__())


def table_part(fails):
    lines = []
    exact = ceil = other = 0
    dmax = F(0)
    d96s, d64s = [], []
    ok = {}
    for p in range(FIRST, LAST + 1):
        h, l = power_of_ten(p)
        ph, pl = scaler(p)
        lp = pwr10to2(p)
        P = F(10) ** p * F(2) ** (95 - lp)
        if not (2**95 <= P < 2**96) or h >> 63 != 1 or (l and h == M64):
            fails.append(f"T {p}")
        pm = ph * 2**32 - pl
        d96 = pm - P
        d64 = h - P / 2**32
        if d96 == 0:
            flag = "exact"
            exact += 1
        elif 0 <= d96 < 1:
            flag = "ceil"
            ceil += 1
        else:
            flag = "nonceil"
            other += 1
        ok[p] = flag != "nonceil"
        dmax = max(dmax, abs(d96))
        d96s.append(d96)
        d64s.append(d64)
        lines.append(f"T {p} lp={lp} hi={h:016x} lo={l:08x} d96={fl(d96, 16)} d64={fl(d64, 16)} {flag}")
    r = 2 + dmax
    lines.append(
        f"S table entries={len(d96s)} exact={exact} ceil={ceil} nonceil={other} "
        f"d96=[{fl(min(d96s), 16)},{fl(max(d96s), 16)}]/2^16 d64=[{fl(min(d64s), 16)},{fl(max(d64s), 16)}]/2^16 "
        f"r={-((-r * 2**16).__floor__())}/2^16"
    )
    if r >= 5:
        fails.append("rmax")
    for p in list(range(0, 27)) + [-1]:
        if not ok[p]:
            fails.append(f"exact/ceiling {p}")
    return lines


def parse_part(fails):
    lines = []
    for p in range(FIRST, LAST + 1):
        groups = {"normal": [], "capped": [], "zero": []}
        for b in range(1, 65):
            path, e, s = shape(p, b)
            groups[path].append(b)
            if path == "normal" and s != 8:
                fails.append(f"P {p} {b} s")
            if path == "capped":
                if not 9 <= s <= 63 or F(2**b - 1) * F(10) ** p * F(2) ** 1074 >= 2**53 - 1:
                    fails.append(f"P {p} {b} capped")
            if path == "zero" and F(2**b - 1) * F(10) ** p > F(1, 2**1075):
                fails.append(f"P {p} {b} zero")
        if groups["normal"]:
            lp = pwr10to2(p)
            if F(10) ** p * F(2) ** (52 - lp) < 2**52 or F(10) ** p * F(2) ** (53 - lp) > 2**54 - 2:
                fails.append(f"P {p} range")
        rng = lambda v: f"{v[0]}..{v[-1]}" if v else "-"
        lines.append(f"P {p} normal={rng(groups['normal'])} capped={rng(groups['capped'])} zero={rng(groups['zero'])}")
    if F(M64) * F(10) ** -349 > F(1, 2**1075):
        fails.append("P below")
    if F(10) ** 348 <= F(2**53 - 1) * 2**971 + F(2) ** 970:
        fails.append("P above")
    lines.append("P <-348 zero: (2^64-1)*10^-349 <= 2^-1075")
    lines.append("P >347 inf: 10^348 > MAX + ulp/2")
    return lines


def sections():
    out = []
    for L in range(1, 53):
        nn = 64 - L
        out.append(("s%d" % L, 0, L, -1074, 1 << (L - 1), 1 << L, nn, -1074 - nn))
    for r in range(1, 2047):
        out.append(("e%d" % r, r, 0, r - 1075, 1 << 52, 1 << 53, 11, r - 1086))
    return out


def ndigits(x):
    return len(str(x))


def split(m0, m1, f):
    out = []
    a = m0
    while a < m1:
        fa = f(a)
        lo, hi = a, m1 - 1
        while lo < hi:
            mid = lo + (hi - lo + 1) // 2
            if f(mid) == fa:
                lo = mid
            else:
                hi = mid - 1
        out.append((a, lo + 1, fa))
        a = lo + 1
    return out


def render_part(fails):
    lines = []
    slacks = []
    for tag, raw, L, q, m0, m1, shv, e in sections():
        p = 17 - pwr2to10(e + 63)
        sh = -(e + pwr10to2(p) + 1)
        p64 = power_of_ten(p)[0]

        def dof(m):
            h = (((m << shv) * p64) >> 64) >> (sh - 1)
            return (h + ((h << 1) & 2)) >> 1

        lo_m = m0 + 1 if (L == 0 and raw >= 2) else m0
        vc = F(2) ** q * F(10) ** p
        vr = F(p64) * F(2) ** (shv - 64 - sh)
        rerr = abs(vr - vc)
        H = F(2) ** (q - 1) * F(10) ** p
        need = H * F(2 ** (MARGIN - 1) - 1, 2 ** (MARGIN - 1))
        for a, b, nd in split(lo_m, m1, lambda m: ndigits(dof(m))):
            verr = rerr * (b - 1)
            half_u = F(5) * F(10) ** (nd - 18) if nd > 17 else F(0)
            maxerr = half_u + F(1, 2) + verr
            if maxerr >= need:
                fails.append(f"R {tag} {nd}")
            slack = (H - maxerr) / H
            if p <= 0 and nd >= 17:
                gap = F(5) * F(10) ** (nd - 15) - F(1, 2) - verr
                if gap <= H * F(2 ** (MARGIN - 1) + 1, 2 ** (MARGIN - 1)):
                    fails.append(f"R {tag} big")
                big = fl((gap - H) / H, 20)
            else:
                big = "-"
            slacks.append(int(fl(slack, 20)))
            lines.append(f"R {tag} p={p} n={nd} m={a:x}..{b:x} slack={fl(slack, 20)} big={big}")
    return lines, slacks


def power_part(fails):
    lines = []
    for r in range(2, 2047):
        bits = r << 52
        text = real_to_text(bits)
        rc, back, call = atof(text)
        if back != bits or rc <= 0:
            fails.append(f"I {r}")
        s, d = call
        w = F(s) * F(10) ** d
        x = F(2) ** (r - 1023)
        ulp = F(2) ** (r - 1075)
        lo = w - (x - ulp / 4)
        hi = x + ulp / 2 - w
        if lo <= ulp / 2**MARGIN or hi <= ulp / 2**MARGIN:
            fails.append(f"I {r} margin")
        slack = 4 * lo if 2 * lo < hi else 2 * hi
        lines.append(f"I {r} {text} slack={fl(slack / ulp, 20)}")
    return lines


def z_part(fails):
    n = 0
    for w in range(1, 10):
        for e in range(-350, 351):
            if -4 <= e <= 16:
                continue
            n += 1
            if convert2(w, e) != convert2(10 * w, e - 1):
                fails.append(f"Z {w}e{e}")
    return f"Z one-digit exponent-notation values={n} agree={n}"


def k_part(fails):
    n_cls = 0
    for n in range(1, 18):
        digs = "".join(str(1 + i % 9) for i in range(n))
        w = int(digs)
        for idp in range(-330, 321):
            for neg in (False, True):
                n_cls += 1
                text = format_g(digs, idp, neg)
                rc, bits, call = atof(text)
                exp = idp - 1
                if exp < -4 or exp > 16:
                    k = 1 if n == 1 else 0
                elif idp >= n:
                    k = idp - n + 1
                else:
                    k = 0
                if call != (w * 10**k, idp - n - k) or rc <= 0 or (bits >> 63 == 1) != neg:
                    fails.append(f"K {n} {idp}")
    return f"K classes={n_cls} digits=1..17 iDP=-330..320 sign=+- ok"


def floor_sum(n, m, a, b):
    """sum_{i<n} floor((a i + b) / m)."""
    ans = 0
    while True:
        if a >= m:
            ans += (n * (n - 1) // 2) * (a // m)
            a %= m
        if b >= m:
            ans += n * (b // m)
            b %= m
        y = a * n + b
        if y < m:
            return ans
        n, b = divmod(y, m)
        m, a = a, m


def count_window(a, m, x0, x1, lo, hi):
    """#x in [x0, x1] with (a x) mod m in [lo, hi]."""
    if x0 > x1:
        return 0
    n = x1 - x0 + 1
    a %= m
    b = a * x0
    return floor_sum(n, m, a, b + m - lo) - floor_sum(n, m, a, b + m - 1 - hi)


def count_affine(a, b, m, x0, x1, lo, hi):
    br = b % m
    l, h = (lo - br) % m, (hi - br) % m
    if l <= h:
        return count_window(a, m, x0, x1, l, h)
    return count_window(a, m, x0, x1, l, m - 1) + count_window(a, m, x0, x1, 0, h)


def f15_part():
    total = 0
    for tag, raw, L, q, m0, m1, shv, e in sections():
        p = 17 - pwr2to10(e + 63)
        vc = F(2) ** q * F(10) ** p
        H = F(2) ** (q - 1) * F(10) ** p
        lop = L == 0 and raw >= 2
        lo_m = m0 + 1 if lop else m0

        def vd(m):
            return ndigits((vc * m).__floor__())

        if lop:
            v = vc * m0
            u = F(10) ** (vd(m0) - 15)
            w = ((v + u / 2) / u).__floor__() * u
            dl = w - v
            if (dl < 0 and -dl <= H / 2) or (dl >= 0 and dl <= H):
                total += 1
        vn, vden = vc.numerator, vc.denominator
        hn, hd = H.numerator, H.denominator
        for a, b, nv in split(lo_m, m1, vd):
            u = 10 ** (nv - 15)
            am = 2 * vn * hd
            bm = u * vden * hd
            mm = u * 2 * vden * hd
            center = u * vden * hd
            rad = 2 * vden * hn
            if rad >= center:
                total += b - a
                continue
            total += count_affine(am, bm, mm, a, b - 1, center - rad + 1, center + rad - 1)
            for edge in (center - rad, center + rad):
                j0, j1 = (a + 1) >> 1, (b - 1) >> 1
                if j0 <= j1:
                    total += count_affine(2 * am, bm, mm, j0, j1, edge, edge)
    return total


def main():
    d = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "proofs")
    fails = []
    out = [
        "# floatproof certificate: SQLite 3.55.0 REAL <-> TEXT (SQLITE.md)",
        "# sqlite3.c sha256 d16663a4682aed21b2e595c68d94758b94c1efba655636093cf18f12b4c1df5a",
        "# Every line is a fact re-derived by `floatproof sqlite-cert check` and tools/check_sqlite.py.",
    ]
    out += table_part(fails)
    out += parse_part(fails)
    rl, slacks = render_part(fails)
    out += rl
    out += power_part(fails)
    out.append(z_part(fails))
    out.append(k_part(fails))
    finite = (2046 << 52) + (1 << 52) - 1
    out.append(f"F digits=15 roundtrip={f15_part()} doubles={finite}")
    out.append(f"S roundtrip render_sections={len(rl)} min_slack={min(slacks)}/2^20 powers_of_two=2045 failures={len(fails)}")
    text = "\n".join(out) + "\n"
    stored = open(os.path.join(d, "sqlite_f64.cert")).read()
    if fails:
        print("check_sqlite: failures:", fails[:10])
        sys.exit(1)
    if text != stored:
        a, b = text.splitlines(), stored.splitlines()
        for i, (x, y) in enumerate(zip(a, b)):
            if x != y:
                print(f"check_sqlite: line {i + 1} differs:\n  python: {x}\n  stored: {y}")
                break
        else:
            print(f"check_sqlite: length differs ({len(a)} vs {len(b)} lines)")
        sys.exit(1)
    print(f"gate: Python re-derivation reproduces sqlite_f64.cert byte for byte ({len(out)} lines)")


if __name__ == "__main__":
    main()
