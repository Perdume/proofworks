#!/usr/bin/env python3
"""Independent checker for crates/fastdate/proofs/joffe64.cert (Python big integers).

Shares no code with the Rust crate. It
  1. checks the constants against Joffe's article (C1 = floor(2^66/146097), C2 = ceil(2^66/1461),
     C3 = floor(2^64/2140)) and recomputes every derived field;
  2. builds the reference calendar by walking day by day from 0000-03-01;
  3. enumerates the pieces in closed form (PROOF.md section 2), checks each piece's output
     against the calendar, and evaluates a bit-exact model of the algorithm at both ends of
     every piece to confirm the closed-form (A, B, C) values;
  4. hashes the 44-byte piece records and compares with pieces_sha256.

Usage: python3 check_cert.py [path/to/joffe64.cert]      (about 15-30 s)
"""
import hashlib, struct, sys, time

M64 = (1 << 64) - 1
P = 146097


def model(k, days):
    """Bit-exact model of the published algorithm (u64/u128 wrap-around)."""
    d_shift = (P * k["eras"] - 719469) & M64
    y_shift = (400 * k["eras"] - 1) & M64
    rev = (d_shift - days) & M64
    cen = (rev * k["c1"]) >> 64
    jul = (rev + cen - cen // 4) & M64
    num = jul * k["c2"]
    hi, low = num >> 64, num & M64
    yrs = (y_shift - hi) & M64
    ypt = (k["ypt_mul"] * low) >> 64
    bump = ypt < k["bump_lim"]
    n = ((yrs % 4) * 512 + (k["shift_lo"] if bump else k["shift_hi"]) - ypt) & M64
    day = ((n % 65536) * k["c3"] >> 64) + 1
    year = (yrs + bump) & M64
    if year >> 63:
        year -= 1 << 64
    return rev, cen, hi, ypt, (year, n >> 16, day)


def walk_era():
    def leap(y):
        return y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)
    out, y, m, d = [], 0, 3, 1
    while len(out) < P:
        out.append((y, m, d))
        d += 1
        ml = 30 if m in (4, 6, 9, 11) else (29 if leap(y) else 28) if m == 2 else 31
        if d > ml:
            d, m = 1, m + 1
            if m > 12:
                m, y = 1, y + 1
    assert (y, m, d) == (400, 3, 1)
    return out


def civil(era, days):
    k, w = divmod(days + 719468, P)
    y, m, d = era[w]
    return 400 * k + y, m, d


def ymd(t):
    return f"{t[0]}-{t[1]:02}-{t[2]:02}"


def days_from_civil(y, m, d):
    """Textbook count (Python floor division is exact), independent of the crate's formula."""
    y -= m <= 2
    era, yoe = divmod(y, 400)
    doy = (153 * ((m + 9) % 12) + 2) // 5 + d - 1
    return era * P + yoe * 365 + yoe // 4 - yoe // 100 + doy - 719468


def main(path):
    t0 = time.time()
    cert = {}
    for line in open(path):
        if line.startswith("#") or " = " not in line:
            continue
        a, b = line.rstrip("\n").split(" = ", 1)
        cert[a.strip()] = b.strip()
    ints = ["eras", "c1", "c2", "c3", "ypt_mul", "bump_lim", "shift_lo", "shift_hi"]
    k = {x: int(cert[x]) for x in ints}
    errors = []

    def expect(field, value):
        if cert.get(field) != str(value):
            errors.append(f"{field}: certificate {cert.get(field)!r}, derived {value!r}")

    # 1. constants as published, and their defining formulas
    published = dict(eras=4726498270, c1=505054698555331, c2=50504432782230121, c3=8619973866219416,
                     ypt_mul=782432, bump_lim=126464, shift_lo=191360, shift_hi=977792)
    if k != published:
        errors.append(f"constants differ from benjoffe.com/fast-date-64: {k}")
    assert k["c1"] == (1 << 66) // P and k["c2"] == -(-(1 << 66) // 1461) and k["c3"] == (1 << 64) // 2140
    d_shift, y_shift = P * k["eras"] - 719469, 400 * k["eras"] - 1
    r1, e2 = (1 << 66) - P * k["c1"], 1461 * k["c2"] - (1 << 66)
    s = 100 * e2
    min_days, max_days = int(cert["min_days"]), int(cert["max_days"])
    rev_max = d_shift - min_days
    assert max_days == d_shift, "the domain starts at rev = 0"
    for f, v in [("d_shift", d_shift), ("y_shift", y_shift), ("r1", r1), ("e2", e2), ("days", rev_max + 1),
                 ("rev_max", rev_max), ("q_max", rev_max // P)]:
        expect(f, v)
    # side conditions of the lemma (PROOF.md 2.1)
    q_top = rev_max // P + 1
    cen = rev_max * k["c1"] >> 64
    side = r1 >= 0 and e2 >= 0 and rev_max + cen - cen // 4 < 1 << 64 and q_top * r1 < 1 << 64 and q_top * s < 1 << 64
    expect("side_conditions", "ok" if side else "FAIL")

    # 2. calendar
    era = walk_era()
    expect("min_date", ymd(civil(era, min_days)))
    expect("max_date", ymd(civil(era, max_days)))

    # 3. pieces
    h = hashlib.sha256()
    pack = struct.Struct("<IQQqQQ").pack
    pieces = mism = endpoint_disagreements = roundtrip = 0
    two64 = 1 << 64
    ym = k["ypt_mul"]
    for p in range(P):
        if p > rev_max:
            break
        qmax = (rev_max - p) // P
        pc = p * k["c1"]
        c0, f = pc >> 64, pc & M64
        yw, mw, dw = era[P - 1 - p]
        q = 0
        while q <= qmax:
            if q * r1 <= f:
                e1, qa = 0, min(f // r1, qmax)
            else:
                e1, qa = -1, qmax
            a = c0 + e1
            j = p + a - a // 4
            jc = j * k["c2"]
            H, L = jc >> 64, jc & M64
            qc = -((L - two64) // s)  # ceil((2^64 - L) / s)
            if q < qc:
                carry, qb = 0, min(qa, qc - 1)
            else:
                carry, qb = 1, qa
            lp = L - carry * two64
            b = H + carry
            while q <= qb:
                ypt = ym * (lp + s * q) >> 64
                qy = min(-((ym * lp - (ypt + 1) * two64) // (ym * s)) - 1, qb)
                bump = ypt < k["bump_lim"]
                n = (y_shift - b) % 4 * 512 + (k["shift_lo"] if bump else k["shift_hi"]) - ypt
                month, day = n >> 16, ((n & 0xFFFF) * k["c3"] >> 64) + 1
                if not (n >= 0 and month == mw and day == dw and y_shift - b + bump == 400 * (k["eras"] - 1) + yw):
                    mism += 1
                # tie the algebra to the algorithm: model at both ends has the same (A, B, C)
                for qq in (q, qy) if qy != q else (q,):
                    rev, cen_, hi_, ypt_, out = model(k, d_shift - (P * qq + p))
                    if (cen_ - 4 * qq, hi_ - 400 * qq, ypt_) != (a, b, ypt) or out != civil(era, d_shift - rev):
                        endpoint_disagreements += 1
                    if days_from_civil(*out) != d_shift - rev:
                        roundtrip += 1
                h.update(pack(p, q, qy, a, b, ypt))
                pieces += 1
                q = qy + 1
    expect("pieces", pieces)
    expect("pieces_sha256", h.hexdigest())
    expect("mismatches", mism)
    if endpoint_disagreements:
        errors.append(f"bit-exact model disagrees with closed form at {endpoint_disagreements} piece ends")
    if roundtrip:
        errors.append(f"textbook days_from_civil disagrees at {roundtrip} piece ends")

    # 4. the two neighbours are counterexamples
    for field, d in [("below_min", min_days - 1), ("above_max", max_days + 1)]:
        got, want = model(k, d)[4], civil(era, d)
        if got == want:
            errors.append(f"{field}: {d} is not a counterexample")
        expect(field, f"{d} gives {ymd(got)} calendar {ymd(want)}")

    dt = time.time() - t0
    if errors:
        print("check_cert.py: FAILED")
        for e in errors:
            print("  " + e)
        return 1
    print(f"check_cert.py: {pieces} pieces, {rev_max + 1} days, digest {h.hexdigest()[:16]}..., "
          f"0 mismatches, both neighbours are counterexamples, {dt:.1f} s: PROVED")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else "crates/fastdate/proofs/joffe64.cert"))
