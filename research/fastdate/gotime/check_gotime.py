#!/usr/bin/env python3
"""Independent checker for crates/fastdate/proofs/gotime.cert (OP-10).

Shares no code with the Rust crate. It transcribes Go's date code again, from
upstream/go1.27.5/excerpt.go, with Python integers masked to Go's widths, takes
the constants from upstream/constants.txt (the extraction from the Go source),
walks its own calendar, recomputes every field of the certificate and compares.

    python3 check_gotime.py crates/fastdate/proofs/gotime.cert

The argument (PROOF.md section 11): in absDays.split the 64-bit day count is only
divided by 146097 (exactly), so for days = 146097*q + p the state (century - 4q, cd)
does not depend on q while 4*days + 3 does not wrap, and the output is that of p
moved by 400*q years; one era of residues decides the whole range. dateToAbsDays
is the same in reverse. The time.Time paths only add offsets modulo 2^64.
"""
import hashlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
UP = os.path.join(HERE, "upstream")

M64 = (1 << 64) - 1
M32 = (1 << 32) - 1
I64_MIN, I64_MAX = -(1 << 63), (1 << 63) - 1
PERIOD = 146097
SPD = 86400


def s64(x):
    x &= M64
    return x - (1 << 64) if x >> 63 else x


# ---------------------------------------------------------------- calendar

def walk_era():
    """(year, month, day) for each of the 146097 days from 0000-03-01."""
    def length(y, m):
        if m == 2:
            return 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28
        return 30 if m in (4, 6, 9, 11) else 31
    out = []
    y, m, d = 0, 3, 1
    while len(out) < PERIOD:
        out.append((y, m, d))
        d += 1
        if d > length(y, m):
            d, m = 1, m + 1
            if m == 13:
                m, y = 1, y + 1
    assert (y, m, d) == (400, 3, 1)
    return out


ERA = walk_era()
INDEX = {ymd: w for w, ymd in enumerate(ERA)}


def march0(y, m, d):
    """Days from 0000-03-01, or None for a non-date."""
    k = (y - (1 if m < 3 else 0)) // 400
    w = INDEX.get((y - 400 * k, m, d))
    return None if w is None else PERIOD * k + w


def from_march0(a):
    k, r = divmod(a, PERIOD)
    y, m, d = ERA[r]
    return 400 * k + y, m, d


UNIX0 = march0(1970, 1, 1)


def yday(a):
    return a - march0(from_march0(a)[0], 1, 1) + 1


def weekday(a):  # Sunday = 0; 1970-01-01 was a Thursday
    return (a - UNIX0 + 4) % 7


def iso_week(a):
    thu = a - ((weekday(a) + 6) % 7 + 1) + 4
    return from_march0(thu)[0], (yday(thu) - 1) // 7 + 1


def ymd(y, m, d):
    return f"{y}-{m:02d}-{d:02d}"


def ymd_hms(unix):
    day, s = divmod(unix, SPD)
    return f"{ymd(*from_march0(UNIX0 + day))}T{s // 3600:02d}:{s % 3600 // 60:02d}:{s % 60:02d}Z"


# ---------------------------------------------------------------- Go, transcribed

def load_constants():
    c = {}
    for line in open(os.path.join(UP, "constants.txt")):
        k, v = line.split(" = ")
        c[k] = int(v)
    return c


C = load_constants()
AY = C["absolute_years"]
U2I = (C["unix_to_internal_years"] * 365 + C["unix_to_internal_years"] // 4
       - C["unix_to_internal_years"] // 100 + C["unix_to_internal_years"] // 400) * SPD
I2A = (AY * 146097 // 400 + C["march_thru_december"]) * SPD  # AY*365.2425 is exact (AY % 400 == 0)
U2A = U2I + I2A
LO = -U2A  # absoluteToUnix


def go_split(days):
    d = (4 * days + 3) & M64
    century = d // C["split_div"]
    cd = ((d % C["split_mod"]) & M32) | 3
    prod = C["cyear_mul"] * cd                 # bits.Mul32
    hi, lo = prod >> 32, prod & M32
    return century, hi, lo // C["ayday_div"] // 4, cd


def go_ayday_split(ayday):
    d = (C["amonth_mul"] * (ayday & M32) + C["amonth_add"]) & M32
    return d >> C["amonth_shift"], 1 + (d & 0xFFFF) // C["mday_div"]


def go_year(century, cyear, jf):
    return s64(s64((century * 100 - AY) & M64) + cyear + jf)


def go_date(days):
    century, cyear, ayday, _ = go_split(days)
    amonth, day = go_ayday_split(ayday)
    jf = 1 if ayday >= C["march_thru_december"] else 0
    return go_year(century, cyear, jf), amonth - 12 * jf, day


def go_year_yday(days):
    century, cyear, ayday, _ = go_split(days)
    jf = 1 if ayday >= C["march_thru_december"] else 0
    leap = (1 if cyear % 4 == 0 else 0) & ((1 if cyear != 0 else 0) | (1 if century % 4 == 0 else 0))
    return go_year(century, cyear, jf), ayday + C["yday_offset"] + (leap & ~jf) - 365 * jf


def go_weekday(days):
    return ((days + 3) & M64) % C["weekday_mod"]


def go_iso_week(days):
    wd = go_weekday((days - 1) & M64)
    thu = (days + ((4 - (wd + 1)) & M64)) & M64
    y, yd = go_year_yday(thu)
    return y, (yd - 1) // 7 + 1


def go_date_to_abs_days(year, month, day):
    amonth = month & M32
    jf = 1 if amonth < 3 else 0
    amonth = (amonth + 12 * jf) & M32
    y = ((year & M64) - jf + AY) & M64
    ayday = ((C["ayday_from_amonth_mul"] * amonth - C["ayday_from_amonth_sub"]) & M32) >> C["ayday_from_amonth_shift"]
    century, cyear = y // 100, y % 100
    cday = ((C["cday_mul"] * cyear) & M32) // 4
    centurydays = ((C["centurydays_mul"] * century) & M64) // 4
    return (centurydays + (s64(((cday + ayday) & M32) + day - 1) & M64)) & M64


def go_norm(hi, lo, base):
    if lo < 0:
        n = (-lo - 1) // base + 1
        hi, lo = s64(hi - n), s64(lo + n * base)
    if lo >= base:
        n = lo // base
        hi, lo = s64(hi + n), s64(lo - n * base)
    return hi, lo


def go_unix(sec, nsec):
    """time.Unix(sec, nsec) -> (ext, nsec)."""
    if nsec < 0 or nsec >= 10**9:
        n = abs(nsec) // 10**9 * (1 if nsec >= 0 else -1)  # Go's division truncates
        sec, nsec = s64(sec + n), nsec - n * 10**9
        if nsec < 0:
            nsec, sec = nsec + 10**9, s64(sec - 1)
    return s64(sec + U2I), nsec


def go_time_unix(ext):
    return s64(ext - U2I)


def go_abs_sec(ext, off):
    return (go_time_unix(ext) + (off or 0) + U2A) & M64


def go_time_date(year, month, day, hour, mi, sec, nsec, off):
    year, m = go_norm(year, month - 1, 12)
    month = m + 1
    sec, nsec = go_norm(sec, nsec, 10**9)
    mi, sec = go_norm(mi, sec, 60)
    hour, mi = go_norm(hour, mi, 60)
    day, hour = go_norm(day, hour, 24)
    unix = s64(s64(go_date_to_abs_days(year, month, day)) * SPD + s64(hour * 3600 + mi * 60 + sec) + LO)
    if off:
        unix = s64(unix - off)
    return go_unix(unix, nsec)


# ---------------------------------------------------------------- the certificate

def splitmix(state):
    state = (state + 0x9E3779B97F4A7C15) & M64
    z = state
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
    return z ^ (z >> 31)


def pick(seed, mx):
    return 0 if mx == 0 else 1 + splitmix(seed) % mx


def sha(data):
    return hashlib.sha256(data).hexdigest()


K1_HI = (M64 - 3) // 4
K1_ISO_HI = K1_HI - 3


def kernel(days):
    y, m, d = go_date(days)
    y2, yd = go_year_yday(days)
    iy, iw = go_iso_week(days) if days <= K1_ISO_HI else (0, 0)
    if y2 != y:
        return None
    return (y, m, d, yd, go_weekday(days), iy, iw)


def truth(abs0, a, iso):
    x = abs0 + a
    y, m, d = from_march0(x)
    iy, iw = iso_week(x) if iso else (0, 0)
    return (y, m, d, yday(x), weekday(x), iy, iw)


class Differs(Exception):
    pass


def derive(expected=None):
    """Every certificate field, in order. With `expected` (the certificate's fields),
    stops with Differs at the first field that does not match."""
    f = []
    problems = []

    def put(k, v):
        f.append((k, str(v)))
        i = len(f) - 1
        if expected is not None and (i >= len(expected) or expected[i] != f[i]):
            got = f[i]
            exp = expected[i] if i < len(expected) else ("(none)", "")
            raise Differs(f"certificate {exp[0]} = {exp[1]}\n              derived     {got[0]} = {got[1]}")
    abs0 = march0(-AY, 3, 1)

    put("format", "fastdate-gotime-1")
    put("go_releases", "go1.24.0 ..= go1.27.5 (date arithmetic unchanged; excerpts of go1.24.7 and go1.27.5 pinned)")
    for name, path in [("go1.24.7", "go1.24.7/excerpt.go"), ("go1.27.5", "go1.27.5/excerpt.go"), ("constants", "constants.txt")]:
        put(f"sha256_{name}", sha(open(os.path.join(UP, path), "rb").read()))
    for k, v in C.items():
        put(f"const_{k}", v)
    put("unix_to_absolute", U2A)
    put("era_walk_sha256", sha(b"".join(bytes([y >> 8, y & 255, m, d]) for y, m, d in ERA)))

    # K1
    h = hashlib.sha256()
    evals = bad = 0
    for p in range(PERIOD):
        q_max = (K1_HI - p) // PERIOD
        q_iso = (K1_ISO_HI - p) // PERIOD
        base = go_split(p)
        for k, q in enumerate([0, pick(p, q_max), q_max, q_iso]):
            days = PERIOD * q + p
            g = kernel(days)
            iso = days <= K1_ISO_HI
            t = truth(abs0, days, iso)
            s = go_split(days)
            inv = ((s[0] - 4 * q) & M64) == base[0] and s[3] == base[3]
            evals += 1
            if g != t or not inv:
                bad += 1
                problems.append(f"k1: days {days}: go {g}, calendar {t}, invariant {inv}")
            if k == 0:
                for v in (g[0] + AY, g[1], g[2], g[3], g[4], g[5] + AY, g[6]):
                    h.update((v & M64).to_bytes(8, "little"))
    put("k1_days", f"0 ..= {K1_HI}")
    put("k1_iso_week_days", f"0 ..= {K1_ISO_HI}")
    put("k1_reachable_days", f"0 ..= {M64 // SPD} (floor((2^64 - 1) / 86400), every absSeconds)")
    put("k1_residues", PERIOD)
    put("k1_evaluations", evals)
    put("k1_mismatches", bad)
    put("k1_outputs_sha256", h.hexdigest())
    wrong = K1_HI + 1
    g, t = go_date(wrong), truth(abs0, wrong, False)
    put("k1_first_wrong", f"{wrong}: go {ymd(*g)}, calendar {ymd(*t[:3])}")

    # K2
    c_max = M64 // C["centurydays_mul"]
    h = hashlib.sha256()
    bad = 0
    last = None
    for w in range(PERIOD):
        yr, m, d = ERA[w]
        r = yr - (1 if m < 3 else 0)
        q_max = (c_max - r // 100) // 4
        for k, q in enumerate([0, pick(w + (1 << 32), q_max), q_max]):
            year = yr - AY + 400 * q
            g = go_date_to_abs_days(year, m, d)
            want = PERIOD * q + w
            if g != want:
                bad += 1
                problems.append(f"k2: {ymd(year, m, d)}: go {g}, calendar {want}")
            if k == 0:
                h.update(g.to_bytes(8, "little"))
            if k == 2 and (last is None or (year, m, d) > last):
                last = (year, m, d)
    put("k2_dates", f"{ymd(-AY, 3, 1)} ..= {ymd(*last)}")
    put("k2_residues", PERIOD)
    put("k2_mismatches", bad)
    put("k2_outputs_sha256", h.hexdigest())
    above = 100 * (c_max + 1) - AY
    put("k2_first_wrong_above", f"{ymd(above, 3, 1)}: go {go_date_to_abs_days(above, 3, 1)}, calendar {march0(above, 3, 1) - abs0}")
    put("k2_first_wrong_below", f"{ymd(-AY, 2, 29)}: go {go_date_to_abs_days(-AY, 2, 29)}, calendar -1")

    # T1
    side = [
        U2A % SPD == 0,
        LO >= I64_MIN,
        I64_MAX + U2A < (1 << 64),
        M64 // SPD <= K1_ISO_HI,
        AY % 400 == 0,
        abs0 - UNIX0 == -(U2A // SPD),
        C["split_div"] == PERIOD and C["split_mod"] == PERIOD,
        C["centurydays_mul"] == PERIOD,
        PERIOD % C["weekday_mod"] == 0 and C["weekday_mod"] == 7,
    ]
    put("t1_unix_seconds", f"{LO} ..= {I64_MAX}")
    put("t1_instants", f"{ymd_hms(LO)} ..= {ymd_hms(I64_MAX)}")
    put("t1_epoch", f"absolute day 0 = Unix day {abs0 - UNIX0} = {ymd_hms(LO)}")
    bad = 0

    def check_t1(s, o):
        ext, _ = go_unix(s, 0)
        local = s + o
        a = (local + U2A) // SPD
        tr = truth(abs0, a, True)
        days = go_abs_sec(ext, o) // SPD
        g = (*go_date(days), go_year_yday(days)[1], go_weekday(days), *go_iso_week(days))
        sod = (local + U2A) % SPD
        clk = go_abs_sec(ext, o) % SPD
        good = g == tr and clk == sod
        inside = local >= LO and local + U2A < (1 << 64)
        return good == inside

    for s in [LO, LO + 1, LO + 86399, LO + 86400, 0, I64_MAX - 1, I64_MAX, LO - 1, LO - 86400, I64_MIN]:
        bad += not check_t1(s64(s), 0)
    for o in [-50400, -3600, 3600, 50400]:
        for s in [LO - o - 1, LO - o, I64_MAX]:
            if I64_MIN <= s <= I64_MAX:
                bad += not check_t1(s, o)
    gy_lo = go_date(go_abs_sec(go_unix(I64_MIN, 0)[0], 0) // SPD)[0]
    gy_hi = go_date(go_abs_sec(go_unix(LO - 1, 0)[0], 0) // SPD)[0]
    ty_lo = from_march0(UNIX0 + I64_MIN // SPD)[0]
    ty_hi = from_march0(UNIX0 + (LO - 1) // SPD)[0]
    put("t1_below", f"{LO - I64_MIN} int64 seconds below the range, calendar years {ty_lo} ..= {ty_hi}: "
                    "all wrong (the absolute seconds wrap, Go's years are positive)")
    put("t1_boundary_mismatches", bad)
    if gy_lo <= 0 or gy_hi < gy_lo or ty_hi >= 0:
        problems.append("t1: wrapped years")

    # T2
    def t2(y, m, d, s):
        ext, _ = go_time_date(y, m, d, 0, 0, s, 0, 0)
        return go_time_unix(ext), (march0(y, m, d) - UNIX0) * SPD + s

    bad = 0
    last_day = I64_MAX // SPD + UNIX0
    last_q = (last_day - abs0) // PERIOD - 1
    for q in (0, last_q):
        for w in range(PERIOD):
            yr, m, d = ERA[w]
            g, want = t2(yr - AY + 400 * q, m, d, 0)
            if g != want:
                bad += 1
                problems.append(f"t2: {ymd(yr - AY + 400 * q, m, d)}: go {g}, calendar {want}")
    ly, lm, ld = from_march0(last_day)
    last_s = I64_MAX % SPD
    for y, m, d, s, inside in [(-AY, 3, 1, 0, True), (ly, lm, ld, last_s, True), (-AY, 2, 29, 86399, False), (ly, lm, ld, last_s + 1, False)]:
        g, want = t2(y, m, d, s)
        if (g == want) != inside:
            bad += 1
            problems.append(f"t2 end {ymd(y, m, d)} +{s}")
    put("t2_instants", f"{ymd_hms(LO)} ..= {ymd_hms(I64_MAX)}")
    put("t2_mismatches", bad)
    h = hashlib.sha256()
    coincide = bad = 0
    for w in range(PERIOD):
        yr, m, d = ERA[w]
        year = yr - AY - 400

        def delta(y):
            return (go_date_to_abs_days(y, m, d) - (march0(y, m, d) - abs0)) % (1 << 64)

        d0 = delta(year)
        coincide += d0 % (1 << 57) == 0
        h.update((d0 % (1 << 62)).to_bytes(8, "little"))
        j_max = (year - I64_MIN) // 400
        for j in (1, pick(w + (2 << 32), j_max), j_max):
            if (delta(year - 400 * j) - d0) % (1 << 62):
                bad += 1
                problems.append(f"t2 period: {ymd(year, m, d)} - 400*{j}")
        g, want = t2(year, m, d, 0)
        coincide += g == want
    put("t2_pre_epoch_residues", PERIOD)
    put("t2_pre_epoch_correct", coincide)
    put("t2_pre_epoch_period_mismatches", bad)
    put("t2_pre_epoch_delta_sha256", h.hexdigest())
    put("side_conditions", "ok" if all(side) else f"FAILED: {side}")
    return f, problems


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: check_gotime.py CERT")
    want = []
    for line in open(sys.argv[1]):
        if line.startswith("#") or not line.strip():
            continue
        k, v = line.rstrip("\n").split(" = ", 1)
        want.append((k, v))
    try:
        got, problems = derive(want)
    except Differs as e:
        print(f"check_gotime: {e}\ncheck_gotime: FAILED")
        sys.exit(1)
    digest = hashlib.sha256("".join(f"{k} = {v}\n" for k, v in got).encode()).hexdigest()
    got.append(("digest", digest))
    ok = want == got
    if not ok:
        for w, g in zip(want, got):
            if w != g:
                print(f"check_gotime: certificate {w[0]} = {w[1]}\n              derived     {g[0]} = {g[1]}")
        if len(want) != len(got):
            print(f"check_gotime: {len(want)} fields in the certificate, {len(got)} derived")
    for p in problems[:10]:
        print("check_gotime:", p)
    need = {"k1_mismatches": "0", "k2_mismatches": "0", "t1_boundary_mismatches": "0", "t2_mismatches": "0",
            "t2_pre_epoch_correct": "0", "t2_pre_epoch_period_mismatches": "0", "side_conditions": "ok"}
    d = dict(got)
    for k, v in need.items():
        if d.get(k) != v:
            print(f"check_gotime: {k} = {d.get(k)}")
            ok = False
    ok = ok and not problems
    print(f"check_gotime: {len(got)} fields re-derived from upstream/constants.txt and a walked calendar, "
          f"digest {digest[:16]}...: {'PROVED' if ok else 'FAILED'}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
