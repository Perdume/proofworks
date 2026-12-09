#!/usr/bin/env python3
"""Independent checker for crates/fastdate/proofs/series64.cert (Python big integers).

Shares no code with the Rust crate. For every [function] section it
  1. rebuilds the residue classes x = P*t + s of the affine form
     v = x*M + Z + sum(x >> s_i)  (mod 2^w) with its own arithmetic (PROOF.md section 6),
     solves each class's run around x0 in closed form, and recomputes the proved range,
     the first counterexamples and the SHA-256 of the 104-byte class records;
  2. evaluates a bit-exact model of the C++ function at both ends of every run, at the
     slope step, and at every counterexample.
For every [ordinal64] section it
  3. walks one 400-year era from 0000-01-01, enumerates the pieces of the proved window
     in closed form (PROOF.md section 8), checks each against the era, evaluates a
     bit-exact model of ordinal_benjoffe_fast64 (with an int64 input) at both ends of
     every piece, and recomputes the SHA-256 of the 45-byte piece records;
  4. checks that the day before and the day after the window are wrong.
Constants come from dow_functions.tsv (generated from the C++ header by gen_dow.py) and
from the articles (leap year, ordinal), not from the Rust sources.

Usage: python3 check_series64.py [path/to/series64.cert]
"""
import csv, hashlib, os, struct, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
M64 = (1 << 64) - 1


def le(v, n, signed=False):
    return v.to_bytes(n, "little", signed=signed)


# ------------------------------------------------------------------ functions

def load_dow():
    out = {}
    with open(os.path.join(HERE, "dow_functions.tsv"), encoding="utf-8") as f:
        for r in csv.DictReader(f, delimiter="\t"):
            out[r["name"]] = r
    return out


class Affine:
    """A function of the affine shape with its reference."""

    def __init__(self, name, w, M, Z, shifts, lo, hi, period, model, good, interval, claim):
        self.name, self.w, self.M, self.Z, self.shifts = name, w, M, Z, shifts
        self.lo, self.hi, self.P = lo, hi, period
        self.model, self.good, self.interval, self.claim = model, good, interval, claim


def dow_item(r):
    w = int(r["width"])
    assert r["form"] == "affine" and w == 64
    M, Z = int(r["M"]), int(r["Z"])
    shifts = [] if r["shifts"] == "-" else [int(x) for x in r["shifts"].split(",")]
    add, plus = int(r["add"]), int(r["plus"])
    lo, hi = int(r["dom_lo"]), int(r["dom_hi"])
    P = 7 << max(shifts, default=0)

    def model(x):  # C++: uint64 arithmetic; rd >> s is arithmetic for int64_t, logical for uint64_t
        v = x * M + Z + sum(x >> s for s in shifts)
        return v & M64, (v & M64) >> 61

    def ref(x):
        return (x + add) % 7 + plus

    def interval(s):
        t = ref(s)
        return t << 61, (t + 1) << 61

    return Affine(r["name"], 64, M, Z, shifts, lo, hi, P, model, lambda x: model(x)[1] == ref(x), interval,
                  (int(r["claim_lo"]), int(r["claim_hi"])))


def textbook(y):
    return y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)


def leap64_item():
    # isleap64_benjoffe, fast-date-benchmarks benchmarks/leap_tests.cpp (e35f46b8)
    MUL, CUT, BIAS = 1106804644422573097, 737869762948382065, (1 << 63) // 100 * 100

    def model(y):
        v = (((y + BIAS) & M64) * MUL) & M64
        cen = v < CUT
        return v, y % (16 if cen else 4) == 0

    def interval(r):
        # which v make the answer right for y = 400t + r (y % 16 and y % 4 depend on r only)
        if r % 4:
            return 0, 1 << 64
        if r % 100:
            return (0, 1 << 64) if r % 16 == 0 else (CUT, 1 << 64)
        return (0, 1 << 64) if r % 400 == 0 else (0, CUT)

    return Affine("isleap64_benjoffe (sporule)", 64, MUL, (BIAS * MUL) & M64, [], -(1 << 63), (1 << 63) - 1, 400,
                  model, lambda y: model(y)[1] == textbook(y), interval, None)


def ceil_div(a, b):
    return -((-a) // b)


def prove_affine(f, x0=0):
    """Closed-form runs per class. Returns (lo, hi, fail_below, fail_above, records)."""
    W = 1 << f.w
    lo, hi, fb, fa = f.lo, f.hi, None, None
    recs, classes = [], []
    d = (f.P * f.M + sum(f.P >> s for s in f.shifts)) % W
    if d > W // 2:
        d -= W
    for s in range(f.P):
        c = (s * f.M + f.Z + sum(s >> k for k in f.shifts)) % W
        a, b = f.interval(s)
        t_min, t_max = ceil_div(f.lo - s, f.P), (f.hi - s) // f.P
        t0 = ceil_div(x0 - s, f.P)
        whole = b - a == W
        assert whole or abs(d) <= W - (b - a), "a step could jump over the wrong values"

        def ok(t):
            return whole or a <= (c + d * t) % W < b

        def up(t):  # last t' >= t of the run (t correct)
            if whole or d == 0:
                return t_max
            u = c + d * t
            k = (u - a) // W
            end = t + (b + k * W - 1 - u) // d if d > 0 else t + (u - a - k * W) // (-d)
            return min(end, t_max)

        def down(t):
            if whole or d == 0:
                return t_min
            u = c + d * t
            k = (u - a) // W
            end = t - (u - a - k * W) // d if d > 0 else t - (b + k * W - 1 - u) // (-d)
            return max(end, t_min)

        t_hi = up(t0) if t0 <= t_max and ok(t0) else t0 - 1
        t_lo = down(t0 - 1) if t0 > t_min and ok(t0 - 1) else t0
        if t_hi < t_max:
            x = f.P * (t_hi + 1) + s
            fa = x if fa is None else min(fa, x)
            hi = min(hi, x - 1)
        if t_lo > t_min:
            x = f.P * (t_lo - 1) + s
            fb = x if fb is None else max(fb, x)
            lo = max(lo, x + 1)
        recs.append(le(s, 8) + le(c, 16) + le(d, 16, True) + le(a, 16) + le(b, 16) + le(t_lo, 16, True) + le(t_hi, 16, True))
        classes.append((s, c, d, a, b, t_lo, t_hi))
    return lo, hi, fb, fa, recs, classes, d


def check_affine(f, sec):
    errs = []
    lo, hi, fb, fa, recs, classes, d = prove_affine(f)
    W = 1 << f.w
    for s, c, dd, a, b, t_lo, t_hi in classes:
        if t_lo > t_hi:
            continue
        for t in (t_lo, t_hi):
            x = f.P * t + s
            v, _ = f.model(x)
            if v != (c + dd * t) % W:
                errs.append("%s x=%d: model value differs from c + d*t" % (f.name, x))
            if not f.good(x):
                errs.append("%s x=%d: wrong at a run end" % (f.name, x))
        if t_lo < t_hi:
            x = f.P * t_lo + s
            if (f.model(x + f.P)[0] - f.model(x)[0]) % W != dd % W:
                errs.append("%s s=%d: slope differs" % (f.name, s))
    for x in (fb, fa):
        if x is not None and f.good(x):
            errs.append("%s x=%d: counterexample is correct" % (f.name, x))
    fmt = lambda v: "-" if v is None else str(v)
    want = {
        "width": str(f.w), "period": str(f.P), "m": str(f.M), "z": str(f.Z),
        "shifts": ",".join(map(str, f.shifts)) or "-",
        "domain": "%d..=%d" % (f.lo, f.hi), "x0": "0",
        "claim": "-" if f.claim is None else "%d..=%d" % f.claim,
        "proved": "%d..=%d" % (lo, hi), "fail_below": fmt(fb), "fail_above": fmt(fa),
        "classes_sha256": hashlib.sha256(b"".join(recs)).hexdigest(),
    }
    if f.claim is None:
        want["verdict"] = "no claim"
    elif f.claim[0] < lo or f.claim[1] > hi:
        want["verdict"] = "FAILS"
    elif f.claim == (lo, hi):
        want["verdict"] = "exact"
    else:
        want["verdict"] = "holds, range is wider"
    for k, v in want.items():
        if sec.get(k) != v:
            errs.append("%s: %s = %s in the certificate, %s derived" % (f.name, k, sec.get(k), v))
    return errs, want["verdict"]


# ------------------------------------------------------------------ ordinal64

P_ERA = 146097
C1 = (4 << 64) // 146097             # floor(2^66 / 146097), the article's CEN_MUL
C2 = -((-(4 << 64)) // 1461)         # ceil(2^66 / 1461), JUL_MUL
CUT = (365 << 64) // 36525           # floor(2^64 * 365 / 36525), CEN_CUT


def walk_era():
    out, y, o = [], 0, 1
    while len(out) < P_ERA:
        lp = textbook(y)
        out.append((y, o, lp))
        o += 1
        if o > 365 + lp:
            y, o = y + 1, 1
    assert (y, o) == (400, 1)
    return out


def ord_model(eras, days):
    """ordinal_benjoffe_fast64::to_date with an int64 day number and an int64 year."""
    d_shift = (P_ERA * eras + 719162 + 366) & M64
    day = (days + d_shift) & M64
    c_n = day * C1
    cen, cpt = c_n >> 64, c_n & M64
    ijy = cen % 4 == 0 or cpt > CUT
    jul = (day - cen // 4 + cen) & M64
    y_n = jul * C2
    yrs, ypt = y_n >> 64, y_n & M64
    year = (yrs - 400 * eras) & M64
    if year >> 63:
        year -= 1 << 64
    ordinal = ((ypt * 1461) >> 66) + ijy
    return (day, cen, ijy, yrs, ypt), (year, ordinal, yrs % 4 == 0 and ijy)


def ord_ref(era, days):
    k, p = divmod(days - (-719162 - 366), P_ERA)   # days since 0000-01-01
    y, o, lp = era[p]
    return 400 * k + y, o, lp


def check_ordinal(sec, era):
    errs = []
    eras = int(sec["eras"])
    r1 = (1 << 66) - P_ERA * C1
    e2 = 1461 * C2 - (1 << 66)
    for k, v in (("cen_mul", C1), ("jul_mul", C2), ("cen_cut", CUT), ("r1", r1), ("e2", e2)):
        if int(sec[k]) != v:
            errs.append("ordinal64: %s = %s, article gives %d" % (k, sec[k], v))
    d_shift = P_ERA * eras + 719162 + 366
    lo, hi = (int(x) for x in sec["proved"].split("..="))
    if lo < -d_shift:
        errs.append("ordinal64: window starts below day 0 (wraps)")
    day_lo, day_hi = lo + d_shift, hi + d_shift
    assert day_hi < (1 << 64) // 146100 * 146097, "jul would wrap"
    recs, npieces, nbad = [], 0, 0
    W = 1 << 64
    for p in range(P_ERA):
        q_lo, q_hi = ceil_div(day_lo - p, P_ERA), (day_hi - p) // P_ERA
        if q_lo > q_hi:
            continue
        assert q_hi * r1 < W and 100 * e2 * q_hi < W
        q = q_lo
        while q <= q_hi:
            a = (p * C1 - q * r1) // W
            a_end = (p * C1 - a * W) // r1
            cpt = p * C1 - q * r1 - a * W
            ijy = a % 4 == 0 or cpt > CUT
            if a % 4 == 0 or not ijy:
                i_end = a_end
            else:
                i_end = (p * C1 - a * W - CUT - 1) // r1
            j = p + a - a // 4
            n = j * C2 + 100 * e2 * q
            b = n // W
            ypt = n - b * W
            b_end = ((b + 1) * W - 1 - j * C2) // (100 * e2)
            o = (ypt * 1461) >> 66
            thr = ceil_div((o + 1) << 66, 1461)
            o_end = q + (thr - 1 - ypt) // (100 * e2)
            end = min(a_end, i_end, b_end, o_end, q_hi)
            y, od, lp = era[p]
            if not (b == y and o + ijy == od and ((b % 4 == 0) and ijy) == lp):
                nbad += 1
            for qq in (q, end):
                (day, cen, ij, yrs, yp), _ = ord_model(eras, P_ERA * qq + p - d_shift)
                if (cen - 4 * qq, ij, yrs - 400 * qq, (yp * 1461) >> 66) != (a, ijy, b, o) or day != P_ERA * qq + p:
                    errs.append("ordinal64: model differs from the closed form at p=%d q=%d" % (p, qq))
            recs.append(struct.pack("<IQQqBQQ", p, q, end, a, ijy, b, o))
            npieces += 1
            q = end + 1
    got = {"pieces": str(npieces), "pieces_sha256": hashlib.sha256(b"".join(recs)).hexdigest(),
           "wrong_pieces": str(nbad), "days": str(hi - lo + 1), "d_shift": str(d_shift),
           "y_shift": str(400 * eras)}
    for k, v in got.items():
        if sec.get(k) != v:
            errs.append("ordinal64: %s = %s in the certificate, %s derived" % (k, sec.get(k), v))
    if nbad:
        errs.append("ordinal64: %d wrong pieces" % nbad)
    for d in (lo - 1, hi + 1):
        if ord_model(eras, d)[1] == ord_ref(era, d):
            errs.append("ordinal64: %d is right, so the range is not maximal" % d)
    for k, d in (("below_min", lo - 1), ("above_max", hi + 1)):
        g, r = ord_model(eras, d)[1], ord_ref(era, d)
        line = "%d gives (%d, %d, %s) calendar (%d, %d, %s)" % (d, g[0], g[1], str(g[2]).lower(), r[0], r[1], str(r[2]).lower())
        if sec.get(k) != line:
            errs.append("ordinal64: %s = %s, derived %s" % (k, sec.get(k), line))
    return errs, npieces


def sections(path):
    secs, cur = [], None
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("#") or not line.strip():
            continue
        if line.startswith("["):
            cur = {"__head__": line[1:-1]}
            secs.append(cur)
        elif cur is not None:
            k, v = line.split(" = ", 1)
            cur[k] = v
    return secs


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "../../../crates/fastdate/proofs/series64.cert")
    t = time.time()
    dow = load_dow()
    leap = leap64_item()
    era = walk_era()
    errs, n_fun, n_exact, n_pieces = [], 0, 0, 0
    secs = sections(path)
    seen = set()
    for sec in secs:
        kind, _, name = sec["__head__"].partition(" ")
        if kind == "function":
            f = dow_item(dow[name]) if name in dow else leap if name == leap.name else None
            if f is None:
                errs.append("unknown function " + name)
                continue
            e, verdict = check_affine(f, sec)
            errs += e
            n_fun += 1
            n_exact += verdict == "exact"
            seen.add(name)
        elif kind == "ordinal64":
            e, n = check_ordinal(sec, era)
            errs += e
            n_pieces += n
    expected = {n for n, r in dow.items() if r["width"] == "64" and r["ptype"] in ("int64_t", "uint64_t")} | {leap.name}
    if seen != expected:
        errs.append("certificate covers %d of the %d 64-bit functions" % (len(seen & expected), len(expected)))
    for e in errs[:20]:
        print("check_series64.py:", e)
    ok = not errs
    print("check_series64.py: %d functions (%d claims exact), %d ordinal64 pieces, %d errors, %.1f s: %s"
          % (n_fun, n_exact, n_pieces, len(errs), time.time() - t, "PROVED" if ok else "FAILED"))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
