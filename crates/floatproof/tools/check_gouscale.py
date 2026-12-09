#!/usr/bin/env python3
"""Independent re-derivation of the Go uscale certificates (GOUSCALE.md).

usage: check_gouscale.py [PROOFS_DIR]

Shares no code with the Rust derivation (src/gouscale.rs, src/gouscale_cert.rs):
its own transcription of Go's uscale.go (Python integers, explicit 64-bit
masks), its own floor_sum and window listing, its own shortest-decimal and
round-to-nearest references (fractions.Fraction), and its own exhaustive check
of lemma U for word sizes 2..5. It rebuilds the four certificates and compares
them byte for byte with the stored files. Only the table file
data/go_pow10tab.txt (extracted from Go's source) is shared, and every entry is
re-derived from its definition here too.
"""
import os
import sys
from fractions import Fraction

M64 = (1 << 64) - 1
HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 256

# Formats: name, fraction bits, exponent bits, IEEE bias.
F64 = ("f64", 52, 11, 1023)
F32 = ("f32", 23, 8, 127)
PARSE_P = {"f64": (-345, 310), "f32": (-70, 40)}


def load_table():
    rows = []
    with open(os.path.join(HERE, "..", "data", "go_pow10tab.txt")) as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            p, hi, lo, _be = line.split()
            rows.append((int(p), int(hi, 16), int(lo, 16)))
    assert rows[0][0] == -348 and rows[-1][0] == 347 and len(rows) == 696
    return {p: (hi, lo) for p, hi, lo in rows}


# ---- Go's code, transcribed ----

def log10pow2(x):
    return (x * 78913) >> 18


def log2pow10(x):
    return (x * 108853) >> 15


def skewed(e):
    return (e * 631305 - 261663) >> 21


def uscale_w(w, x, pmhi, pmlo, s):
    mask = (1 << w) - 1
    prod = x * pmhi
    hi, mid = prod >> w, prod & mask
    s %= w
    if (hi >> s) << s != hi:
        return (hi >> s) | 1
    mid2 = (x * pmlo) >> w
    if mid < mid2:
        hi = (hi - 1) & mask
    return (hi >> s) | (1 if ((mid - mid2) & mask) > 1 else 0)


def uscale(x, pre):
    return uscale_w(64, x, pre[0], pre[1], pre[2])


def prescale(tab, e, p, lp):
    hi, lo = tab[p]
    return (hi, lo, -(e + lp + 3))


def go_consts(fmt):
    _, mb, eb, bias = fmt
    return mb, eb, bias, 1 - bias - 63


def short_float(tab, fmt, m, e):
    mb, _, _, min_exp = go_consts(fmt)
    z = 63 - mb
    if m == 1 << 63 and e > min_exp:
        p = -skewed(e + z)
        lo_end, hi_end = m - (1 << (z - 2)), m + (1 << (z - 1))
    elif e >= min_exp:
        p = -log10pow2(e + z)
        lo_end, hi_end = m - (1 << (z - 1)), m + (1 << (z - 1))
    else:
        z += min_exp - e
        p = -log10pow2(e + z)
        lo_end, hi_end = m - (1 << (z - 1)), m + (1 << (z - 1))
    odd = (m >> z) & 1
    pre = prescale(tab, e, p, log2pow10(p))
    dmin = ((uscale(lo_end, pre) + odd) + 3) >> 2
    dmax = (uscale(hi_end, pre) - odd) >> 2
    d = dmax // 10
    if d * 10 >= dmin:
        return d, -(p - 1)
    d = dmin
    if d < dmax:
        u = uscale(m, pre)
        d = (u + 1 + ((u >> 2) & 1)) >> 2
    return d, -p


def go_shortest(tab, fmt, bits):
    mb, eb, bias, _ = go_consts(fmt)
    exp = (bits >> mb) & ((1 << eb) - 1)
    mant = bits & ((1 << mb) - 1)
    if exp == 0:
        exp = 1
    else:
        mant |= 1 << mb
    exp -= bias
    s = 64 - mant.bit_length()
    d, p = short_float(tab, fmt, mant << s, exp - s - mb)
    while d % 10 == 0:
        d //= 10
        p += 1
    return d, p


def go_parse(tab, fmt, d, p):
    mb, eb, bias, _ = go_consts(fmt)
    b = d.bit_length()
    lp = log2pow10(p)
    cap = bias - 1 + mb
    e = min(cap, mb + 1 - b - lp)
    pre = prescale(tab, e - (64 - b), p, lp)
    if pre[2] >= 64:
        return 0, False
    u = uscale((d << (64 - b)) & M64, pre)
    sh = 1 if u >= (1 << (mb + 1)) * 4 - 2 else 0
    u = (u >> sh) | (u & 1)
    e -= sh
    m = (u + 1 + ((u >> 2) & 1)) >> 2
    e = -e
    if m & (1 << mb) == 0:
        return m, False
    k = bias + mb
    inf = (1 << eb) - 1
    if e >= inf - k:
        return inf << mb, True
    return (m & ~(1 << mb)) | ((k + e) << mb), False


# ---- references ----

def value(fmt, bits):
    """(c, q, narrow) for a finite positive pattern: value c * 2^q."""
    _, mb, eb, bias = fmt
    r = bits >> mb
    frac = bits & ((1 << mb) - 1)
    if r == 0:
        return frac, 1 - bias - mb, False
    return frac | (1 << mb), r - bias - mb, frac == 0 and r > 1


def sig_len(n):
    while n % 10 == 0:
        n //= 10
    return len(str(n))


def ref_shortest(c, q, narrow):
    """Fewest significant digits, then closest, then even last digit."""
    v = Fraction(c) * Fraction(2) ** q
    ulp = Fraction(2) ** q
    lo = v - (ulp / 4 if narrow else ulp / 2)
    hi = v + ulp / 2
    closed = c % 2 == 0

    def members(j):
        g = Fraction(10) ** j
        a, b = lo / g, hi / g
        fa, fb = a.numerator // a.denominator, b.numerator // b.denominator
        m0 = (fa if fa == a else fa + 1) if closed else fa + 1
        m1 = fb if (closed or fb != b) else fb - 1
        return [m * g for m in range(m0, m1 + 1)], j

    j = len(str(hi.numerator // hi.denominator)) + 1
    while True:
        cand, _ = members(j)
        if cand:
            break
        j -= 1
    best = None
    for jj in (j, j - 1):
        for x in members(jj)[0]:
            digits = x / Fraction(10) ** jj
            assert digits.denominator == 1
            n = digits.numerator
            key = (sig_len(n), abs(x - v), str(n).rstrip("0")[-1] in "13579")
            if best is None or key < best[0]:
                best = (key, n, jj)
    n, e = best[1], best[2]
    while n % 10 == 0:
        n //= 10
        e += 1
    return n, e


def ref_round(fmt, d, p):
    """Round d * 10^p to nearest even: (bits, overflow)."""
    _, mb, eb, bias = fmt
    v = Fraction(d) * Fraction(10) ** p
    k = v.numerator.bit_length() - v.denominator.bit_length()
    while Fraction(2) ** k > v:
        k -= 1
    while Fraction(2) ** (k + 1) <= v:
        k += 1
    q = max(k - mb, 1 - bias - mb)
    t = v / Fraction(2) ** q
    m = t.numerator // t.denominator
    rem = t - m
    if rem > Fraction(1, 2) or (rem == Fraction(1, 2) and m % 2 == 1):
        m += 1
    if m == 1 << (mb + 1):
        m >>= 1
        q += 1
    inf = (1 << eb) - 1
    if m < 1 << mb:
        return m, False
    biased = q + bias + mb
    if biased >= inf:
        return inf << mb, True
    return (m - (1 << mb)) | (biased << mb), False


# ---- floor_sum and windows ----

def floor_sum(n, m, a, b):
    """sum_{i<n} floor((a*i + b) / m)."""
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
    """#{x in [x0, x1] : (a*x) mod m in [lo, hi]}."""
    if x0 > x1 or lo > hi:
        return 0
    n = x1 - x0 + 1
    a %= m
    b = a * x0
    return floor_sum(n, m, a, b + m - lo) - floor_sum(n, m, a, b + m - 1 - hi)


def list_window(a, m, x0, x1, lo, hi, out):
    c = count_window(a, m, x0, x1, lo, hi)
    if c == 0:
        return
    if x0 == x1:
        out.append(x0)
        return
    mid = (x0 + x1) // 2
    list_window(a, m, x0, mid, lo, hi, out)
    list_window(a, m, mid + 1, x1, lo, hi, out)


def scan(n, d, j0, j1):
    """(exact, danger, sorted danger list) for f = (j*n mod d)/d."""
    total = j1 - j0 + 1
    exact = total if d == 1 else j1 // d - (j0 - 1) // d
    if d <= 1 << 63:
        return exact, 0, []
    a_hi = d >> 64
    b_lo = d - (-(-d // (1 << 63))) + 1
    # A member is in danger iff 1 <= r <= a_hi or b_lo <= r <= d - 1.
    js = []
    list_window(n, d, j0, j1, 1, a_hi, js)
    list_window(n, d, j0, j1, b_lo, d - 1, js)
    if len(js) > LIMIT:
        raise ValueError("too many window members")
    js.sort()
    return exact, len(js), js


def two_five(a, c):
    n = d = 1
    if a >= 0:
        n <<= a
    else:
        d <<= -a
    if c >= 0:
        n *= 5 ** c
    else:
        d *= 5 ** -c
    return n, d


def exact_unrounded(j, a, c):
    n, d = two_five(a, c)
    q, r = divmod(j * n, d)
    return q | (1 if r else 0)


# ---- certificate sections ----

class Fail(Exception):
    pass


def table_line(tab):
    exact = 0
    for p in range(-348, 348):
        lp = log2pow10(p)
        v = Fraction(10) ** p * Fraction(2) ** (127 - lp)
        if not (2 ** 127 <= v < 2 ** 128):
            raise Fail(f"table p={p}: lp={lp} wrong")
        pm = -((-v.numerator) // v.denominator)
        exact += v.denominator == 1
        hi, lo = tab[p]
        if hi * 2 ** 64 - lo != pm:
            raise Fail(f"table p={p}: entry is not the ceiling")
    return f"T pow10 p=-348..347 entries=696 exact={exact}"


def spot(tab_pre, k, a_s, c, js, danger, what):
    for j in js:
        if j in danger:
            continue
        if uscale(j << k, tab_pre) != exact_unrounded(j, a_s, c):
            raise Fail(f"{what}: spot check failed at j={j:#x}")


def fmt_dec(d):
    return f"{d[0]}e{d[1]}"


def check_format(tab, fmt, bits):
    got = go_shortest(tab, fmt, bits)
    want = ref_shortest(*value(fmt, bits))
    if got != want:
        raise Fail(f"{fmt[0]} {bits:#x}: Go {got} reference {want}")
    return fmt_dec(got)


def format_section(tab, fmt, r, sub_len):
    name, mb, eb, bias = fmt
    if sub_len == 0:
        e = r - bias - 63
        z = 63 - mb
        tag = str(r)
        s_lo = (1 << mb) if r == 1 else (1 << mb) + 1
        s_hi = (1 << (mb + 1)) - 1
    else:
        L = sub_len
        e = 1 - bias - (64 - L) - mb
        z = 64 - L
        tag = f"sub{L}"
        s_lo, s_hi = 1 << (L - 1), (1 << L) - 1
    j0, j1 = 2 * s_lo - 1, 2 * s_hi + 1
    p = -log10pow2(e + z)
    lp = log2pow10(p)
    s = -(e + lp + 3)
    width = Fraction(2) ** (e + z) * Fraction(10) ** p
    if not (1 <= width < 10) or not (0 <= s <= 63):
        raise Fail(f"{name} {tag}: premise")
    explicit = []
    sig = s_lo
    while sig <= s_hi and (2 * sig - 1) * width < 20:
        explicit.append(sig)
        sig += 1
    a, c = z - 2 + p - lp, p
    n, d = two_five(a, c)
    pre = prescale(tab, e, p, lp)
    exact, danger, js = scan(n, d, j0, j1)
    spot(pre, z - 1, a - s, c, [j0, j0 // 2 + j1 // 2, j1], js, f"{name} {tag}")
    lines, xs = [], list(explicit)
    for j in js:
        code = uscale(j << (z - 1), pre)
        want = exact_unrounded(j, a - s, c)
        lines.append(f"D {tag} j={j:x} code={code:x} exact={want:x} {'same' if code == want else 'DIFF'}")
        if code != want:
            for sg in ([j // 2] if j % 2 == 0 else [(j + 1) // 2, (j - 1) // 2]):
                if s_lo <= sg <= s_hi:
                    xs.append(sg)
    xs = sorted(set(xs))
    out = [f"E {tag} e={e} z={z} p={p} s={s} j={j0:x}..{j1:x} tau=j*2^{a}*5^{c} exact={exact} danger={danger} explicit={len(xs)}"]
    out += lines
    raw = r if sub_len == 0 else 0
    for sg in xs:
        frac = sg - (1 << mb) if sub_len == 0 else sg
        out.append(f"X {tag} {sg:x} {check_format(tab, fmt, (raw << mb) | frac)}")
    return out


def irregular(tab, fmt, r):
    name, mb, eb, bias = fmt
    e = r - bias - 63
    z = 63 - mb
    p = -skewed(e + z)
    w = Fraction(3, 4) * Fraction(2) ** (e + z) * Fraction(10) ** p
    if not (1 <= w < 10):
        raise Fail(f"{name} binade {r}: skewed width")
    return f"I {r} p={p} {check_format(tab, fmt, r << mb)}"


def parse_section(tab, fmt, p):
    name, mb, eb, bias = fmt
    cap = bias - 1 + mb
    lp = log2pow10(p)
    out = []
    b_normal = mb + 1 - lp - cap
    if b_normal <= 64:
        e_x, s = mb + 1 - 64 - lp, 60 - mb
        if (2 ** 64 - 1) * Fraction(2) ** e_x * Fraction(10) ** p >= 2 ** (mb + 2) - 1:
            raise Fail(f"{name} parse p={p}: top premise")
        a, c = p - 1 - lp, p
        n, d = two_five(a, c)
        pre = prescale(tab, e_x, p, lp)
        assert pre[2] == s
        exact, danger, js = scan(n, d, 1 << 63, M64)
        spot(pre, 0, a - s, c, [1 << 63, 3 << 62, M64], js, f"{name} parse {p}")
        out.append(f"E {p} lp={lp} s={s} x=8000000000000000..ffffffffffffffff tau=x*2^{a}*5^{c} exact={exact} danger={danger}")
        for x in js:
            code = uscale(x, pre)
            want = exact_unrounded(x, a - s, c)
            out.append(f"D {p} x={x:x} code={code:x} exact={want:x} {'same' if code == want else 'DIFF'}")
            if code != want:
                for k in range(0, min((x & -x).bit_length() - 1, 63) + 1):
                    if 64 - k >= b_normal:
                        dd = x >> k
                        got = go_parse(tab, fmt, dd, p)
                        if got != ref_round(fmt, dd, p):
                            raise Fail(f"{name} parse {dd}e{p}")
                        out.append(f"X {p} d={dd:x} {got[0]:x}{' range' if got[1] else ''}")
    for b in range(1, min(b_normal - 1, 64) + 1):
        e = min(cap, mb + 1 - b - lp)
        s = -(e - (64 - b) + lp + 3)
        if e != cap:
            raise Fail("cap")
        if s >= 64:
            if (2 ** b - 1) * Fraction(10) ** p * Fraction(2) ** (cap + 1) > 1:
                raise Fail(f"{name} parse p={p} b={b}: zero shortcut")
            out.append(f"C {p} b={b} s={s} zero")
            continue
        a, c = 64 - b + p - 1 - lp, p
        n, d = two_five(a, c)
        pre = prescale(tab, e - (64 - b), p, lp)
        j0, j1 = 1 << (b - 1), (1 << b) - 1
        exact, danger, js = scan(n, d, j0, j1)
        spot(pre, 64 - b, a - s, c, [j0, j0 // 2 + j1 // 2, j1], js, f"{name} parse {p} b={b}")
        out.append(f"C {p} b={b} s={s} tau=j*2^{a}*5^{c} exact={exact} danger={danger}")
        for j in js:
            code = uscale(j << (64 - b), pre)
            want = exact_unrounded(j, a - s, c)
            out.append(f"D {p} b={b} j={j:x} code={code:x} exact={want:x} {'same' if code == want else 'DIFF'}")
            if code != want:
                got = go_parse(tab, fmt, j, p)
                if got != ref_round(fmt, j, p):
                    raise Fail(f"{name} parse {j}e{p}")
                out.append(f"X {p} d={j:x} {got[0]:x}{' range' if got[1] else ''}")
    return out


def header(kind, name):
    return (
        f"# Go strconv {kind} certificate, {name} (internal/strconv/uscale.go, go1.27.0..go1.27.5,\n"
        "# uscale.go sha256 bd6b0f22f08b35182c18103b1dad93590bb54f007da1eda908daf44f4331a8b8).\n"
        "# Table: data/go_pow10tab.txt (Go's pow10tab.go sha256 aae76904...). Format: GOUSCALE.md.\n"
    )


def assemble(head, tline, lines, extra):
    sec = sum(1 for l in lines if l[0] in "EC")
    dl = sum(1 for l in lines if l[0] == "D")
    diff = sum(1 for l in lines if l[0] == "D" and l.endswith("DIFF"))
    xl = sum(1 for l in lines if l[0] == "X")
    body = "".join(l + "\n" for l in lines + extra)
    return head + tline + "\n" + body + f"S sections={sec} window_calls={dl} differing_calls={diff} explicit={xl} irregular={len(extra)} failures=0\n"


def format_cert(tab, fmt):
    name, mb, eb, _ = fmt
    lines = []
    for L in range(1, mb + 1):
        lines += format_section(tab, fmt, 0, L)
    for r in range(1, (1 << eb) - 1):
        lines += format_section(tab, fmt, r, 0)
    extra = [irregular(tab, fmt, r) for r in range(2, (1 << eb) - 1)]
    return assemble(header("shortest-output", name), table_line(tab), lines, extra)


def parse_cert(tab, fmt):
    p0, p1 = PARSE_P[fmt[0]]
    lines = []
    for p in range(p0, p1 + 1):
        lines += parse_section(tab, fmt, p)
    return assemble(header("parsing", fmt[0]), table_line(tab), lines, [])


# ---- lemma U, exhaustively for small words ----

def lemma_u(w):
    G, W = 1 << (2 * w), 1 << w
    cases = 0
    for x in range(W):
        for hi in range(W):
            for lo in range(W):
                pm = hi * W - lo
                if pm < 1:
                    continue
                for s in range(w):
                    cases += 1
                    c = uscale_w(w, x, hi, lo, s)
                    if x == 0:
                        if c != 0:
                            raise Fail(f"lemma U w={w} x=0")
                        continue
                    top, bot = x * pm, x * pm - x  # T in (bot, top]
                    for k in range(bot // G, top // G + 1):
                        if bot < k * G <= top:
                            if c != (k >> s) | (1 if k % (1 << s) else 0):
                                raise Fail(f"lemma U w={w} x={x} hi={hi} lo={lo} s={s} exact")
                        if max(k * G + W, bot) < min(k * G + G - 2 * W, top):
                            if c != (k >> s) | 1:
                                raise Fail(f"lemma U w={w} x={x} hi={hi} lo={lo} s={s} inexact")
    return cases


def main():
    proofs = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "proofs")
    tab = load_table()
    ok = True
    try:
        n = sum(lemma_u(w) for w in range(2, 6))
        print(f"pycheck: lemma U holds for every case at w = 2..5 ({n} cases)")
    except Fail as e:
        print(f"pycheck: {e}")
        ok = False
    for fmt in (F64, F32):
        for kind, fn in (("", format_cert), ("parse_", parse_cert)):
            path = os.path.join(proofs, f"gouscale_{kind}{fmt[0]}.cert")
            try:
                text = fn(tab, fmt)
            except Fail as e:
                print(f"pycheck: {path}: derivation failed: {e}")
                ok = False
                continue
            stored = open(path).read()
            if text == stored:
                print(f"pycheck: {os.path.basename(path)} reproduced byte for byte ({text.splitlines()[-1]})")
            else:
                a, b = text.splitlines(), stored.splitlines()
                for i, (x, y) in enumerate(zip(a, b)):
                    if x != y:
                        print(f"pycheck: {path}: first difference at line {i + 1}:\n  python: {x}\n  stored: {y}")
                        break
                else:
                    print(f"pycheck: {path}: length differs ({len(a)} vs {len(b)} lines)")
                ok = False
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
