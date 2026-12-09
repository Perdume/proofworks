#!/usr/bin/env python3
"""Independent checker for crates/fastdate/proofs/javatime.cert (OP-10, Java part).

Shares no code with the Rust crate. It transcribes java.time's epoch-day code
again, from upstream/jdk-27.0.1/excerpt.java (with Java's truncating division and
64/32-bit wrapping), takes the constants from upstream/constants.txt (the
extraction from the JDK source), walks its own calendar, recomputes every field of
the certificate and compares. It stops at the first field that differs.

    python3 check_javatime.py crates/fastdate/proofs/javatime.cert

The argument (PROOF.md part IV): with zeroDay = 146097*Q + p, the negative branch
of ofEpochDay moves zeroDay to exactly p and sets adjust = 400*Q; the non-negative
branch has yearEst = 400*Q + yearEst(p) and the same doyEst as p. toEpochDay adds
exactly 146097 days per 400 years inside each sign branch of its leap-day count.
One era of residues and one era of dates on each side of year 0 decide everything.
"""
import hashlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
UP = os.path.join(HERE, "upstream")

M64 = (1 << 64) - 1
I64_MIN, I64_MAX = -(1 << 63), (1 << 63) - 1
I32_MIN, I32_MAX = -(1 << 31), (1 << 31) - 1
PERIOD = 146097
RELEASES = ["jdk-21.0.13", "jdk-25.0.5", "jdk-27.0.1"]


class Differs(Exception):
    pass


def wrap(x, bits=64):
    x &= (1 << bits) - 1
    return x - (1 << bits) if x >> (bits - 1) else x


def jdiv(a, b):
    """Java's / on long: truncates toward zero."""
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def jrem(a, b):
    return a - b * jdiv(a, b)


# ---------------------------------------------------------------- calendar

def length(y, m):
    if m == 2:
        return 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28
    return 30 if m in (4, 6, 9, 11) else 31


def walk_era():
    """(year, month, day) for each of the 146097 days from 0000-03-01."""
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


def ymd(y, m, d):
    return f"{y}-{m:02d}-{d:02d}"


# ---------------------------------------------------------------- java.time, transcribed

def load_constants():
    c = {}
    for line in open(os.path.join(UP, "constants.txt")):
        k, v = line.rstrip("\n").split(" = ")
        c[k] = v if k.startswith("leap_rule_") else int(v)
    return c


C = load_constants()


def is_leap(rule, y):
    """IsoChronology.isLeapYear(long): 'textbook' (JDK 21) or 'mask16' (Year.isLeap, JDK 25+)."""
    if rule == "textbook":
        return (y & 3) == 0 and (jrem(y, 100) != 0 or jrem(y, 400) == 0)
    return (y & 3) == 0 if (y & 15) == 0 else ((y & 3) == 0 and jrem(y, 100) != 0)


def year_days(y):
    return wrap(365 * y + jdiv(y, 4) - jdiv(y, 100) + jdiv(y, 400))


def of_epoch_day(e):
    """LocalDate.ofEpochDay: ((year, month, day), (zeroDay, adjust, yearEst)) or None (throws)."""
    if not C["epoch_day_min"] <= e <= C["epoch_day_max"]:
        return None
    cyc = C["days_per_cycle"]
    zero = wrap(e + C["days_0000_to_1970"])
    zero = wrap(zero - C["march_shift"])
    adjust = 0
    if zero < 0:
        cycles = jdiv(wrap(zero + 1), cyc) - 1
        adjust = wrap(cycles * 400)
        zero = wrap(zero + wrap(-cycles * cyc))
    year = jdiv(wrap(C["year_est_mul"] * zero + C["year_est_add"]), cyc)
    doy = wrap(zero - year_days(year))
    if doy < 0:
        year -= 1
        doy = wrap(zero - year_days(year))
    trace = (zero, adjust, year)
    year = wrap(year + adjust)
    d0 = wrap(doy, 32)
    m0 = jdiv(wrap(d0 * C["month_mul"] + C["month_add"], 32), C["month_div"])
    month = m0 + 3
    if month > 12:
        month -= 12
    dom = d0 - jdiv(wrap(m0 * C["dom_mul"] + C["dom_add"], 32), C["dom_div"]) + 1
    if d0 >= C["jan_doy"]:
        year += 1
    return (wrap(year, 32), month, dom), trace


def of(rule, y, m, d):
    """LocalDate.of(int, int, int): the date or None (throws)."""
    if not (C["year_min"] <= y <= C["year_max"] and 1 <= m <= 12 and 1 <= d <= 31):
        return None
    if d > 28:
        dom = (29 if is_leap(rule, y) else 28) if m == 2 else 30 if m in (4, 6, 9, 11) else 31
        if d > dom:
            return None
    return y, m, d


def to_epoch_day(rule, date):
    y, m, d = date
    total = wrap(365 * y)
    if y >= 0:
        total += jdiv(y + 3, 4) - jdiv(y + 99, 100) + jdiv(y + 399, 400)
    else:
        total -= jdiv(y, -4) - jdiv(y, -100) + jdiv(y, -400)
    total += jdiv(C["to_month_mul"] * m - C["to_month_sub"], C["to_month_div"])
    total += d - 1
    if m > 2:
        total -= 1
        if not is_leap(rule, y):
            total -= 1
    return wrap(total - C["days_0000_to_1970"])


# ---------------------------------------------------------------- the certificate

class SplitMix:
    def __init__(self, s):
        self.s = s & M64

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & M64
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
        return z ^ (z >> 31)


def pick(seed, hi):
    return 0 if hi == 0 else 1 + SplitMix(seed).next() % hi


def sha_file(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def derive(want):
    """The certificate's fields in order; raises Differs at the first one unlike `want`."""
    got, problems = [], []
    expected = dict(want)
    order = [k for k, _ in want]

    def put(k, v):
        v = str(v)
        i = len(got)
        if i >= len(order) or order[i] != k or expected[k] != v:
            have = f"{order[i]} = {expected[order[i]]}" if i < len(order) else "nothing"
            raise Differs(f"field {i + 1}: derived {k} = {v}, certificate has {have}")
        got.append((k, v))

    put("format", "fastdate-javatime-1")
    put("jdk_releases", "jdk-21.0.13, jdk-25.0.5, jdk-27.0.1 (same epoch-day arithmetic; leap test textbook in 21, mask16 in 25+)")
    for rel in RELEASES:
        put(f"sha256_{rel}", sha_file(os.path.join(UP, rel, "excerpt.java")))
    put("sha256_constants", sha_file(os.path.join(UP, "constants.txt")))
    for k, v in C.items():
        if not k.startswith("leap_rule_"):
            put(f"const_{k}", v)
    rules = [C["leap_rule_jdk-21.0.13"], C["leap_rule_jdk-25.0.5"]]
    if rules != ["textbook", "mask16"] or C["leap_rule_jdk-27.0.1"] != "mask16":
        raise Differs(f"leap rules in constants.txt: {rules}")

    # J1: ofEpochDay on every residue of zeroDay, at five cycle counts each.
    shift = C["days_0000_to_1970"] - C["march_shift"]
    zmin, zmax = C["epoch_day_min"] + shift, C["epoch_day_max"] + shift
    h = hashlib.sha256()
    bad = 0
    for p in range(PERIOD):
        base = of_epoch_day(p - shift)
        q_max = (zmax - p) // PERIOD
        q_min = -((p - zmin) // PERIOD)
        for k, q in enumerate((0, pick(p, q_max), q_max, -pick(p + (1 << 32), -q_min), q_min)):
            z = PERIOD * q + p
            r = of_epoch_day(z - shift)
            right = False
            if r is not None and base is not None:
                (y, m, d), (zd, adj, ye) = r
                zd0, _, ye0 = base[1]
                if z < 0:
                    inv = zd == zd0 and adj == 400 * q and ye == ye0
                else:
                    inv = zd - PERIOD * q == zd0 and ye - 400 * q == ye0 and adj == 0
                right = inv and (y, m, d) == from_march0(UNIX0 + z - shift)
            if not right:
                bad += 1
                problems.append(f"j1: epochDay {z - shift} (p {p}, q {q}): java {r}, calendar {from_march0(UNIX0 + z - shift)}")
            if k == 0 and r is not None:
                y, m, d = r[0]
                h.update(y.to_bytes(4, "little", signed=True) + bytes([m, d]))
    lo, hi = from_march0(UNIX0 + C["epoch_day_min"]), from_march0(UNIX0 + C["epoch_day_max"])
    put("j1_epoch_days", f"{C['epoch_day_min']} ..= {C['epoch_day_max']}")
    put("j1_dates", f"{ymd(*lo)} ..= {ymd(*hi)}")
    put("j1_residues", PERIOD)
    put("j1_mismatches", bad)
    put("j1_outputs_sha256", h.hexdigest())
    outside = [C["epoch_day_min"] - 1, C["epoch_day_max"] + 1, I64_MIN, I64_MAX]
    rej = sum(of_epoch_day(e) is None for e in outside)
    put("j1_outside_rejected", f"{rej} of 4 (epochDay min-1, max+1, Long.MIN_VALUE, Long.MAX_VALUE throw)")

    # J2: LocalDate.of + toEpochDay on one era of dates, moved up and down by 400-year steps.
    bad = 0
    hs = [hashlib.sha256(), hashlib.sha256()]
    idx = 0
    for y0 in range(400):
        for m in range(1, 13):
            for d in range(1, length(y0, m) + 1):
                idx += 1
                up = (C["year_max"] - y0) // 400
                down = (y0 - 400 - C["year_min"]) // 400
                ys = (y0, y0 + 400 * pick(idx + (2 << 32), up), y0 + 400 * up,
                      y0 - 400, y0 - 400 - 400 * pick(idx + (3 << 32), down), y0 - 400 - 400 * down)
                for k, y in enumerate(ys):
                    want_e = march0(y, m, d) - UNIX0
                    for r, rule in enumerate(rules):
                        dt = of(rule, y, m, d)
                        g = None if dt is None else to_epoch_day(rule, dt)
                        if g != want_e:
                            bad += 1
                            problems.append(f"j2 {rule}: {ymd(y, m, d)}: java {g}, calendar {want_e}")
                        if k in (0, 3):
                            hs[r].update((I64_MIN if g is None else g).to_bytes(8, "little", signed=True))
    put("j2_dates", f"{ymd(C['year_min'], 1, 1)} ..= {ymd(C['year_max'], 12, 31)}")
    put("j2_residues", f"{idx} dates x 2 sign branches x 2 leap tests")
    put("j2_mismatches", bad)
    put("j2_outputs_sha256_jdk21", hs[0].hexdigest())
    put("j2_outputs_sha256_jdk25", hs[1].hexdigest())
    invalid = [(C["year_min"] - 1, 12, 31), (C["year_max"] + 1, 1, 1), (1900, 2, 29), (2023, 4, 31),
               (2024, 13, 1), (2024, 0, 1), (2024, 1, 0)]
    rej = sum(of(rule, *t) is None for rule in rules for t in invalid)
    put("j2_invalid_rejected", f"{rej} of 14 (years out of range, Feb 29 of 1900, April 31, month 13 and 0, day 0; both leap tests)")

    # Both leap tests are functions of y mod 400 (every operand is a divisor of 400).
    lbad = 0
    for y in list(range(-400, 400)) + [I64_MIN, I64_MIN + 1, I64_MAX, I64_MAX - 1]:
        truth = y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)
        lbad += sum(is_leap(rule, y) != truth for rule in rules)
    put("leap_tests", "textbook (jdk21) and mask16 (jdk25+) equal the Gregorian rule on years -400..=399 "
        f"and the four extreme longs: {lbad} mismatches")
    if lbad:
        problems.append("leap tests differ")

    side = [
        ("DAYS_PER_CYCLE is the era length", C["days_per_cycle"] == PERIOD),
        ("DAYS_0000_TO_1970 matches the calendar", UNIX0 - march0(0, 1, 1) == C["days_0000_to_1970"]),
        ("zeroDay counts from 0000-03-01", march0(0, 3, 1) - march0(0, 1, 1) == C["march_shift"]),
        ("400 * zeroDay + 591 does not overflow", C["year_est_mul"] * zmax + C["year_est_add"] <= I64_MAX),
        ("the yearEst step is 400 years per era", C["year_est_mul"] == 400),
        ("EPOCH_DAY range is the LocalDate range", lo == (C["year_min"], 1, 1) and hi == (C["year_max"], 12, 31)),
        ("years fit an int", C["year_min"] >= I32_MIN and C["year_max"] <= I32_MAX),
        ("every residue's zeroDay range has both branches", zmin < -PERIOD and zmax > PERIOD),
    ]
    failed = [name for name, ok in side if not ok]
    put("side_conditions", "ok" if not failed else "FAILED: [" + ", ".join(f'"{n}"' for n in failed) + "]")
    return got, problems


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: check_javatime.py CERT")
    want = []
    for line in open(sys.argv[1]):
        if line.startswith("#") or not line.strip():
            continue
        k, v = line.rstrip("\n").split(" = ", 1)
        want.append((k, v))
    try:
        got, problems = derive(want)
    except Differs as e:
        print(f"check_javatime: {e}\ncheck_javatime: FAILED")
        sys.exit(1)
    digest = hashlib.sha256("".join(f"{k} = {v}\n" for k, v in got).encode()).hexdigest()
    got.append(("digest", digest))
    ok = want == got
    if not ok:
        print(f"check_javatime: certificate has {len(want)} fields ending in {want[-1]}, derived {len(got)} ending in {got[-1]}")
    for p in problems[:10]:
        print("check_javatime:", p)
    d = dict(got)
    for k, v in {"j1_mismatches": "0", "j2_mismatches": "0", "side_conditions": "ok"}.items():
        if d.get(k) != v:
            print(f"check_javatime: {k} = {d.get(k)}")
            ok = False
    ok = ok and not problems
    print(f"check_javatime: {len(got)} fields re-derived from upstream/constants.txt and a walked calendar, "
          f"digest {digest[:16]}...: {'PROVED' if ok else 'FAILED'}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
