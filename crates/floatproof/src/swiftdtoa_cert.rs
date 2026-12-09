//! Certificates for Swift's float printer (SwiftDtoa v2), binary64 and float80.
//! Method: SWIFTDTOA.md. Model: [`crate::swiftdtoa`].
//!
//! Claim (Theorem A): for every finite nonzero input the printed decimal reads
//! back to the same value (it lies in the rounding interval, endpoints included
//! only for an even significand) and has the fewest significant digits of all
//! such decimals. Closeness among equally short decimals is not claimed.
//!
//! A section is one binade (or the subnormal range) with value `c * 2^q`,
//! `10^k <= 2^q < 10^(k+1)`, `x = frac(c * 2^q / 10^(k+1)) = (c*N mod D) / D`
//! and half-width `delta = 2^(q-1) / 10^(k+1)`. The spec's outcome only
//! changes where `x +- delta` crosses a multiple of 1/10 (the 20 "cuts"
//! `frac(j/10 +- delta)`), and the code's scaled interval differs from the exact
//! one by less than `R = 3 * 2^-B * 10^(-p-k-1)` in units of x (B = 96 or 242
//! fraction bits, `p` the power of ten the code multiplies by). Lemma S/A2 of
//! SWIFTDTOA.md: when x is farther than R from every cut and the section's
//! preconditions hold (checked here, exactly), the code prints a member of the
//! spec's interval of the spec's length. Every significand with x within R of
//! a cut is enumerated (`S` lines) and checked one by one; where a window holds
//! too many, x takes a few exact values and each residue class lies exactly on
//! a cut, where the error has a fixed sign (`K` lines). One significand of
//! each parity in each gap is also run (hashed into the `E` line).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt::Write;

use crate::bigint::{Big, count_mod_window, first_mod_window_parity, solve_mod_window};
use crate::swiftdtoa::{self, Dec, Version, U256};

/// Most significands a window may hold before it is handled by residue class.
pub const LIMIT: u64 = 256;
/// Most residues a clustered window may hold.
pub const LIMIT_RESIDUES: u64 = 64;
/// Fixed-point bits of the approximate multiplier for huge denominators.
pub const F_APPROX: u32 = 256;
/// Denominators up to this many bits are handled exactly.
pub const EXACT_BITS: u32 = 128;
/// Brute-force bound for the binary64 subnormals (below it the code's
/// seven-digit window is wider than one unit and Lemma S does not apply).
pub const F64_SUB_BRUTE: u64 = 1 << 24;
/// Brute-force bound for the float80 subnormals.
pub const F80_SUB_BRUTE: u64 = 1 << 10;
/// Number of float80 exponents folded into one `X` line.
pub const F80_BLOCK: u32 = 64;

/// The two formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fmt {
    F64,
    F80,
}

impl Fmt {
    pub fn name(self) -> &'static str {
        match self {
            Fmt::F64 => "binary64",
            Fmt::F80 => "float80",
        }
    }
    pub fn hidden(self) -> u64 {
        match self {
            Fmt::F64 => 1 << 52,
            Fmt::F80 => 1 << 63,
        }
    }
    pub fn max_exp(self) -> u32 {
        match self {
            Fmt::F64 => 2046,
            Fmt::F80 => 32766,
        }
    }
    /// Value exponent: the input is `c * 2^q`.
    pub fn q(self, exp: u32) -> i32 {
        match (self, exp) {
            (Fmt::F64, 0) => -1074,
            (Fmt::F64, e) => e as i32 - 1075,
            (Fmt::F80, 0) => -16445,
            (Fmt::F80, e) => e as i32 - 16446,
        }
    }
    /// The code's `binaryExponent`.
    fn binary_exponent(self, exp: u32) -> i32 {
        match (self, exp) {
            (Fmt::F64, 0) => -1021,
            (Fmt::F64, e) => e as i32 - 1022,
            (Fmt::F80, 0) => -16381,
            (Fmt::F80, e) => e as i32 - 16382,
        }
    }
    /// Fraction bits of the scaled interval.
    fn frac_bits(self) -> u32 {
        match self {
            Fmt::F64 => 96,
            Fmt::F80 => 242,
        }
    }
}

/// Run the model (C file unless `ver` says otherwise, injected defect `m`) on
/// `c * 2^q` of exponent field `exp`; `Err` if it reports an arithmetic event
/// (when `strict`) or writes something that is not a decimal.
pub fn model_dec(fmt: Fmt, exp: u32, c: u64, ver: Version, m: u8, strict: bool) -> Result<Dec, &'static str> {
    let out = match fmt {
        Fmt::F64 => {
            let bits = ((exp as u64) << 52) | (c & ((1u64 << 52) - 1));
            swiftdtoa::model64_m(bits, ver, m)
        }
        Fmt::F80 => swiftdtoa::model80(exp as u16, c, ver),
    }
    .ok_or("not finite")?;
    let e = out.events;
    if strict && (e.wrap256 || e.wrap128 || e.bad_shift || e.pow_wrap) {
        return Err("arithmetic event");
    }
    out.decimal().ok_or("not a decimal")
}

/// `2^a2 * 5^a5` as a reduced fraction `(N, D)`.
fn ratio25(a2: i32, a5: i32) -> (Big, Big) {
    let mut n = Big::one();
    let mut d = Big::one();
    if a2 >= 0 { n = n.shl(a2 as u32) } else { d = d.shl((-a2) as u32) }
    if a5 >= 0 { n = n.mul(&Big::pow(5, a5 as u32)) } else { d = d.mul(&Big::pow(5, (-a5) as u32)) }
    (n, d)
}

/// Compare `a * 2^e2` with `10^p`.
fn cmp_pow10(a: &Big, e2: i32, p: i32) -> Ordering {
    let mut l = a.clone();
    let mut r = Big::one();
    if e2 >= 0 { l = l.shl(e2 as u32) } else { r = r.shl((-e2) as u32) }
    if p >= 0 { r = r.mul(&Big::pow(10, p as u32)) } else { l = l.mul(&Big::pow(10, (-p) as u32)) }
    l.cmp(&r)
}

/// `k` with `10^k <= 2^q < 10^(k+1)`.
pub fn k_of(q: i32) -> i32 {
    let mut k = ((q as i64 * 30103).div_euclid(100_000)) as i32;
    while cmp_pow10(&Big::one(), q, k) == Ordering::Less {
        k -= 1;
    }
    while cmp_pow10(&Big::one(), q, k + 1) != Ordering::Less {
        k += 1;
    }
    k
}

fn big_u256(a: &U256) -> Big {
    Big::from_u128(((a.0[3] as u128) << 64) | a.0[2] as u128)
        .shl(128)
        .add(&Big::from_u128(((a.0[1] as u128) << 64) | a.0[0] as u128))
}

/// Exact membership of `digits * 10^exp` in the rounding interval of `c * 2^q`.
fn member(c: u64, q: i32, asym: bool, digits: &Big, exp: i32) -> bool {
    // units of 2^(q-2)
    let mut num = digits.clone();
    let mut den = Big::one();
    if exp >= 0 { num = num.mul(&Big::pow(10, exp as u32)) } else { den = Big::pow(10, (-exp) as u32) }
    if q <= 2 { num = num.shl((2 - q) as u32) } else { den = den.shl((q - 2) as u32) }
    let c4 = Big::from_u128((c as u128) << 2);
    let lo = c4.sub_u64(if asym { 1 } else { 2 }).mul(&den);
    let hi = c4.add_u64(2).mul(&den);
    if c & 1 == 1 { lo < num && num < hi } else { lo <= num && num <= hi }
}

/// Theorem A at one input: `d` is in the interval and a multiple of the
/// coarsest power of ten `10^m` of which the interval holds a multiple (then
/// no decimal in the interval has fewer significant digits, SWIFTDTOA.md section 2;
/// `m >= k - 1` because the interval is at least `0.75 * 2^q` wide).
/// `nd` is `2^q / 10^(k+1)`.
pub fn valid(c: u64, q: i32, k: i32, asym: bool, nd: (&Big, &Big), d: &Dec) -> Result<(), &'static str> {
    if d.digits == 0 {
        return Err("zero");
    }
    let digits = Big::from_u128(d.digits);
    if !member(c, q, asym, &digits, d.exp) {
        return Err("outside the rounding interval");
    }
    // The coarsest scale 10^m (m = k+1, k, k-1) with a multiple in the
    // interval: the one next to the value below or above is in it then.
    let cn = Big::from_u64(c).mul(nd.0);
    let mut need = k - 1;
    for (m, f) in [(k + 1, 1u64), (k, 10), (k - 1, 100)] {
        let n = cn.mul_u64(f).div(nd.1);
        if (!n.is_zero() && member(c, q, asym, &n, m)) || member(c, q, asym, &n.add_u64(1), m) {
            need = m;
            break;
        }
    }
    if d.exp < need {
        return Err("not shortest");
    }
    Ok(())
}

fn fnv(h: &mut u64, s: &str) {
    for b in s.bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}
const FNV0: u64 = 0xcbf2_9ce4_8422_2325;

/// Split `[lo, hi]` (offset by one modulus `m`, so `0 <= lo <= hi < 3m`) into
/// pieces of `[0, m)`.
fn pieces(lo: &Big, hi: &Big, m: &Big) -> Vec<(Big, Big)> {
    let mut out = Vec::new();
    for j in 0..3u64 {
        let base = m.mul_u64(j);
        let top = m.mul_u64(j + 1).sub_u64(1);
        let a = if *lo > base { lo.clone() } else { base.clone() };
        let b = if *hi < top { hi.clone() } else { top };
        if a <= b {
            out.push((a.sub(&base), b.sub(&base)));
        }
    }
    out
}

fn ceil_div(a: &Big, b: &Big) -> Big {
    let (q, r) = a.divrem(b);
    if r.is_zero() { q } else { q.add_u64(1) }
}

/// One derived section.
pub struct Section {
    /// `E` line followed by its `S` and `K` lines.
    pub text: String,
    pub points: u64,
    pub classes: u64,
    pub reps: u64,
    pub fail: Option<String>,
    /// Every significand the section ran through the model (link gate input).
    pub inputs: Vec<u64>,
}

/// Derive the section `c in [c_lo, c_hi]` of exponent field `exp` (non-boundary
/// significands only) with injected defect `m`.
pub fn section(fmt: Fmt, exp: u32, c_lo: u64, c_hi: u64, m: u8) -> Section {
    let mut sec = Section { text: String::new(), points: 0, classes: 0, reps: 0, fail: None, inputs: Vec::new() };
    let q = fmt.q(exp);
    let k = k_of(q);
    let (n, d) = ratio25(q - k - 1, -(k + 1));
    let be = fmt.binary_exponent(exp);
    let b0 = swiftdtoa::decimal_exponent_for_2_to_the(be) - (m == 6) as i32;
    let (p, pd, pu, pe, width, wrap) = match fmt {
        Fmt::F64 => {
            let p = 6 - b0;
            let (a, b, e) = swiftdtoa::pow10_64_m(p, m);
            (p, Big::from_u128(a), Big::from_u128(b), e, 128, false)
        }
        Fmt::F80 => {
            let p = -b0;
            let (a, b, e, w) = swiftdtoa::pow10_80(p);
            (p, big_u256(&a), big_u256(&b), e, 256, w)
        }
    };
    let shift = match fmt {
        Fmt::F64 => 32 - (be + pe),
        Fmt::F80 => 14 - (be + pe),
    };
    let mut why: Vec<&str> = Vec::new();
    // P1: pd <= 10^p * 2^(width-pe) <= pu, pu - pd <= 2.
    if cmp_pow10(&pd, pe - width, p) == Ordering::Greater
        || cmp_pow10(&pu, pe - width, p) == Ordering::Less
        || pu < pd
        || pu.sub(&pd) > Big::from_u64(2)
        || wrap
    {
        why.push("power interval");
    }
    let smax = match fmt {
        Fmt::F64 => 64,
        Fmt::F80 => 32,
    };
    // P2: shift count in range.
    if !(0..smax).contains(&shift) {
        why.push("shift");
        sec.fail = Some(format!("U {exp} shift"));
        let _ = writeln!(sec.text, "U {exp} shift {shift}");
        return sec;
    }
    let s = shift as u32;
    let (mbits, half_shift, v2m) = match fmt {
        Fmt::F64 => (64u32, 11u32, 10u32),
        Fmt::F80 => (128, 64, 63),
    };
    let half = |c: u64| Big::from_u64(c).shl(half_shift).add(&Big::one().shl(half_shift - 1));
    // P3: the scaled upper end stays below 10^7 (seven integer digits) or 10
    // (one integer digit), and the 128-bit rounding-up sum does not wrap.
    let fb = fmt.frac_bits();
    let lim = match fmt {
        Fmt::F64 => Big::pow(10, 7).shl(fb),
        Fmt::F80 => Big::from_u64(10).shl(fb),
    };
    let norm = match fmt {
        Fmt::F64 => Big::pow(10, 6).shl(fb),
        Fmt::F80 => Big::one().shl(fb),
    };
    let up1 = ceil_div(&pu.mul(&half(c_hi)), &Big::one().shl(mbits));
    let u_max = ceil_div(&up1, &Big::one().shl(s));
    if u_max >= lim || (fmt == Fmt::F64 && up1.add(&Big::one().shl(s)).sub_u64(1) >= Big::one().shl(128)) {
        why.push("upper bound");
    }
    let u_min = pd.mul(&half(c_lo)).shr(mbits + s);
    let zcount = |u: &Big| -> i32 {
        let mut z = 0;
        let mut v = u.clone();
        while v < norm && z < 400 {
            v = v.mul_u64(10);
            z += 1;
        }
        z
    };
    let (z0, z1) = (zcount(&u_max), zcount(&u_min));
    if u_min.is_zero() {
        why.push("lower bound");
    }
    // P4: the first digit position is at least the coarse scale.
    if -p - z1 < k + 1 {
        why.push("scale");
    }
    // P5: 2^q/10^k is 1 or at least 1 + 2^-20; 2^q/10^(k+1) at most 1 - 2^-20.
    let two_q = |sh: u32| -> (Big, Big) {
        // (2^q * 2^sh, 1) as numerator and denominator with integer parts
        if q >= 0 { (Big::one().shl(q as u32 + sh), Big::one()) } else { (Big::one().shl(sh), Big::one().shl((-q) as u32)) }
    };
    let p10 = |e: i32| -> (Big, Big) {
        if e >= 0 { (Big::pow(10, e as u32), Big::one()) } else { (Big::one(), Big::pow(10, (-e) as u32)) }
    };
    {
        let (a, ad) = two_q(20);
        let (b, bd) = p10(k);
        // 2^q * 2^20 vs 10^k * (2^20 + 1)
        let lhs = a.mul(&bd);
        let eq = two_q(0).0.mul(&bd) == b.mul(&ad);
        let ge = lhs >= b.mul(&ad).mul_u64((1 << 20) + 1);
        if !(eq || ge) {
            why.push("width near 10^k");
        }
        let (b1, b1d) = p10(k + 1);
        // 2^q * 2^20 <= 10^(k+1) * (2^20 - 1)
        if a.mul(&b1d) > b1.mul(&ad).mul_u64((1 << 20) - 1) {
            why.push("width near 10^(k+1)");
        }
    }
    // P6: the first scale the code examines is at most 3/4 wide in units of
    // that scale (2^q * 10^(p+z) <= 3/4 for every z the section reaches).
    {
        let e = p + z1;
        let (mut l, mut r) = (Big::from_u64(4), Big::from_u64(3));
        if q >= 0 { l = l.shl(q as u32) } else { r = r.shl((-q) as u32) }
        if e >= 0 { l = l.mul(&Big::pow(10, e as u32)) } else { r = r.mul(&Big::pow(10, (-e) as u32)) }
        if l > r {
            why.push("first scale too wide");
        }
    }
    // P7: the radius R = 3 * 2^-fb * 10^(-p-k-1) is at most 2^-60.
    {
        let e = -p - k - 1;
        let (mut l, mut r) = (Big::from_u64(3).shl(60), Big::one().shl(fb));
        if e >= 0 { l = l.mul(&Big::pow(10, e as u32)) } else { r = r.mul(&Big::pow(10, (-e) as u32)) }
        if l > r {
            why.push("radius");
        }
    }
    let exact = (0..=55).contains(&p) && pd == pu && pd.trailing_zeros() + v2m >= mbits + s;
    if !why.is_empty() {
        let _ = writeln!(sec.text, "U {exp} {}", why.join(","));
        sec.fail = Some(format!("U {exp} {}", why.join(",")));
        return sec;
    }
    // Radius: 20 D R = num / den.
    let e10 = -p - k - 1;
    let (rnum, rden) = if e10 >= 0 {
        (d.mul_u64(60).mul(&Big::pow(10, e10 as u32)), Big::one().shl(fb))
    } else {
        (d.mul_u64(60), Big::one().shl(fb).mul(&Big::pow(10, (-e10) as u32)))
    };
    let d20 = d.mul_u64(20);
    let modp = d20.mul(&rden);
    let per = rden.mul_u64(20);
    let approx = d.bits() > EXACT_BITS;
    let two_f = Big::one().shl(F_APPROX);
    let (a_mul, a_mod) = if approx { (n.shl(F_APPROX).div(&d), two_f.clone()) } else { (n.clone(), d.clone()) };
    let err = Big::one().shl(64);
    // cuts in units of 1/(20D)
    let n10 = n.mul_u64(10);
    let mut cuts: Vec<Big> = Vec::new();
    for j in 0..10u64 {
        let base = d.mul_u64(2 * j);
        cuts.push(base.add(&n10).rem(&d20));
        cuts.push(base.add(&d20).sub(&n10).rem(&d20));
    }
    cuts.sort();
    cuts.dedup();
    let lo_c = Big::from_u64(c_lo);
    let hi_c = Big::from_u64(c_hi);
    // map a position range [plo, phi] (units 1/modp, offset by modp) to index pieces
    let to_pieces = |plo: &Big, phi: &Big, inner: bool| -> Vec<(Big, Big)> {
        if plo > phi {
            return Vec::new();
        }
        let (ilo, ihi) = if approx {
            let l = plo.shl(F_APPROX);
            let h = phi.shl(F_APPROX);
            if inner {
                let a = ceil_div(&l, &modp);
                let b = h.div(&modp);
                if b < a.add(&err) {
                    return Vec::new();
                }
                (a, b.sub(&err))
            } else {
                (l.div(&modp).sub(&err), h.div(&modp))
            }
        } else {
            (ceil_div(plo, &per), phi.div(&per))
        };
        if ilo > ihi {
            return Vec::new();
        }
        pieces(&ilo, &ihi, &a_mod)
    };
    let mut points: BTreeSet<u64> = BTreeSet::new();
    let mut classes: BTreeSet<(u64, bool, u64)> = BTreeSet::new();
    for a in &cuts {
        let centre = a.mul(&rden).add(&modp);
        let plo = centre.sub(&rnum);
        let phi = centre.add(&rnum);
        for (lo, hi) in to_pieces(&plo, &phi, false) {
            let cnt = count_mod_window(&a_mul, &a_mod, &lo_c, &hi_c, &lo, &hi);
            if cnt <= Big::from_u64(LIMIT) {
                if cnt.is_zero() {
                    continue;
                }
                let v = solve_mod_window(&a_mul, &a_mod, &lo_c, &hi_c, &lo, &hi, LIMIT as usize).expect("counted");
                for c in v {
                    points.insert(c.to_u64().expect("u64"));
                }
            } else if !approx && hi.sub(&lo) < Big::from_u64(LIMIT_RESIDUES) {
                let mut t = lo.clone();
                while t <= hi {
                    let hit = t.mul_u64(20) == *a;
                    for parity in [false, true] {
                        if let Some(c) = first_mod_window_parity(&a_mul, &a_mod, &lo_c, &hi_c, &t, &t, parity) {
                            if !hit {
                                sec.fail = Some(format!("U {exp} near-miss cluster"));
                            }
                            classes.insert((t.to_u64().expect("small D"), parity, c.to_u64().expect("u64")));
                        }
                    }
                    t = t.add_u64(1);
                }
            } else {
                sec.fail = Some(format!("U {exp} cluster"));
            }
        }
    }
    if let Some(f) = &sec.fail {
        let _ = writeln!(sec.text, "{f}");
        return sec;
    }
    let nd = (&n, &d);
    let mut h = FNV0;
    let mut reps = 0u64;
    for (i, a) in cuts.iter().enumerate() {
        let next = if i + 1 < cuts.len() { cuts[i + 1].clone() } else { cuts[0].add(&d20) };
        let plo = a.mul(&rden).add(&rnum).add_u64(1).add(&modp);
        let phi = next.mul(&rden).add(&modp).sub(&rnum).sub_u64(1);
        for (lo, hi) in to_pieces(&plo, &phi, true) {
            for parity in [false, true] {
                if let Some(c) = first_mod_window_parity(&a_mul, &a_mod, &lo_c, &hi_c, &lo, &hi, parity) {
                    let c = c.to_u64().expect("u64");
                    reps += 1;
                    sec.inputs.push(c);
                    match model_dec(fmt, exp, c, Version::C624, m, true).and_then(|dd| valid(c, q, k, false, nd, &dd).map(|_| dd)) {
                        Ok(dd) => fnv(&mut h, &format!("{c:x}:{};", dd.tag())),
                        Err(e) => {
                            sec.fail = Some(format!("U {exp} gap {c:x} {e}"));
                            let _ = writeln!(sec.text, "U {exp} gap {c:x} {e}");
                            return sec;
                        }
                    }
                }
            }
        }
    }
    let _ = writeln!(
        sec.text,
        "E {exp} q={q} k={k} p={p} s={shift} z={z0}..{z1} exact={} mode={} D={} cuts={} pts={} cls={} reps={reps} h={h:016x}",
        exact as u8,
        if approx { "a" } else { "x" },
        d.bits(),
        cuts.len(),
        points.len(),
        classes.len()
    );
    for &c in &points {
        match model_dec(fmt, exp, c, Version::C624, m, true).and_then(|dd| valid(c, q, k, false, nd, &dd).map(|_| dd)) {
            Ok(dd) => {
                let _ = writeln!(sec.text, "S {c:x} {}", dd.tag());
            }
            Err(e) => {
                let _ = writeln!(sec.text, "U {exp} point {c:x} {e}");
                sec.fail = Some(format!("U {exp} point {c:x} {e}"));
            }
        }
    }
    for &(t, parity, c) in &classes {
        match model_dec(fmt, exp, c, Version::C624, m, true).and_then(|dd| valid(c, q, k, false, nd, &dd).map(|_| dd)) {
            Ok(dd) => {
                let _ = writeln!(sec.text, "K {t} {} {c:x} {}", parity as u8, dd.tag());
            }
            Err(e) => {
                let _ = writeln!(sec.text, "U {exp} class {t} {c:x} {e}");
                sec.fail = Some(format!("U {exp} class {t} {c:x} {e}"));
            }
        }
    }
    sec.points = points.len() as u64;
    sec.classes = classes.len() as u64;
    sec.reps = reps;
    sec.inputs.extend(points.iter().copied());
    sec.inputs.extend(classes.iter().map(|x| x.2));
    sec
}

/// The link-harness input line for significand `c` of exponent field `exp`.
pub fn input_line(fmt: Fmt, exp: u32, c: u64) -> String {
    match fmt {
        Fmt::F64 => format!("f64 {:x}", ((exp as u64) << 52) | (c & ((1u64 << 52) - 1))),
        Fmt::F80 => format!("f80 {exp:x} {c:x}"),
    }
}

/// The boundary significand (a power of two) of exponent field `exp >= 1`:
/// the line text, or the failure.
pub fn boundary(fmt: Fmt, exp: u32, m: u8) -> Result<String, String> {
    let c = fmt.hidden();
    let q = fmt.q(exp);
    let k = k_of(q);
    let (n, d) = ratio25(q - k - 1, -(k + 1));
    // The interval is narrower below only where the predecessor is in the
    // binade below (exponent field 2 and up).
    let asym = exp >= 2;
    let vers: &[Version] = match fmt {
        Fmt::F64 => &[Version::C624, Version::Swift643],
        Fmt::F80 => &[Version::C624],
    };
    let mut line = format!("I {exp}");
    for &v in vers {
        let dd = model_dec(fmt, exp, c, v, m, true).map_err(|e| format!("I {exp} {e}"))?;
        valid(c, q, k, asym, (&n, &d), &dd).map_err(|e| format!("I {exp} {} {e}", dd.tag()))?;
        line.push(' ');
        line.push_str(&dd.tag());
    }
    Ok(line)
}

/// Every significand in `[lo, hi]` of exponent field `exp`, one by one (events
/// allowed: the model reproduces the code's arithmetic exactly). `oracle`
/// gives a known-valid decimal to compare with first (exact check otherwise).
pub fn brute(fmt: Fmt, exp: u32, lo: u64, hi: u64, m: u8, oracle: &dyn Fn(u64) -> Option<Dec>) -> Result<u64, String> {
    let q = fmt.q(exp);
    let k = k_of(q);
    let (n, d) = ratio25(q - k - 1, -(k + 1));
    let mut exact_checks = 0u64;
    for c in lo..=hi {
        let dd = model_dec(fmt, exp, c, Version::C624, m, false).map_err(|e| format!("B {c:x} {e}"))?;
        if oracle(c) == Some(dd) {
            continue;
        }
        exact_checks += 1;
        valid(c, q, k, false, (&n, &d), &dd).map_err(|e| format!("B {c:x} {} {e}", dd.tag()))?;
    }
    Ok(exact_checks)
}

#[cfg(feature = "std")]
mod run_std {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AO};


    /// Derive one certificate: (text, failures). `stop_early` returns at the
    /// first failure (mutation gate).
    pub fn derive(fmt: Fmt, m: u8, threads: usize, stop_early: bool) -> (String, Vec<String>) {
        let mut head = String::new();
        let _ = writeln!(head, "# SwiftDtoa v2 {} certificate (SWIFTDTOA.md), Theorem A: round trip + shortest", fmt.name());
        let _ = writeln!(head, "# model: crates/floatproof/src/swiftdtoa.rs; sources pinned in research/floatproof/swiftdtoa/");
        let _ = writeln!(
            head,
            "# re-derive: floatproof swiftdtoa-cert check{}",
            if fmt == Fmt::F64 { " (and tools/check_swiftdtoa.py)" } else { " f80" }
        );
        let jobs: Vec<u32> = (0..=fmt.max_exp()).collect();
        let results: Vec<Mutex<Option<(String, Vec<String>, [u64; 3])>>> = jobs.iter().map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, AO::Relaxed);
                        if i >= jobs.len() || stop.load(AO::Relaxed) {
                            break;
                        }
                        let exp = jobs[i];
                        let (c_lo, c_hi) = if exp == 0 {
                            (if fmt == Fmt::F64 { F64_SUB_BRUTE } else { F80_SUB_BRUTE }, fmt.hidden() - 1)
                        } else {
                            (fmt.hidden() + 1, if fmt == Fmt::F64 { (1u64 << 53) - 1 } else { u64::MAX })
                        };
                        let s = section(fmt, exp, c_lo, c_hi, m);
                        let mut fails: Vec<String> = s.fail.iter().cloned().collect();
                        let mut text = s.text;
                        if exp == 0 {
                            let hi = if fmt == Fmt::F64 { F64_SUB_BRUTE - 1 } else { F80_SUB_BRUTE - 1 };
                            let r = if fmt == Fmt::F64 {
                                // zmij's subnormal path, proven equal to the exact
                                // reference by proofs/zmij_f64.cert
                                let reg = crate::zmij::Regular::new(crate::zmij::Width::F64, 1);
                                let oracle = |c: u64| {
                                    let (d, _) = crate::zmij::interpret(reg.to_decimal(c));
                                    Some(Dec { digits: d.digits as u128, exp: d.exp }.normalized())
                                };
                                brute(fmt, 0, 1, hi, m, &oracle)
                            } else {
                                brute(fmt, 0, 1, hi, m, &|_| None)
                            };
                            match r {
                                Ok(_) => text.push_str(&format!("B 0 1..{hi} ok\n")),
                                Err(e) => {
                                    text.push_str(&format!("U 0 {e}\n"));
                                    fails.push(e);
                                }
                            }
                        } else {
                            match boundary(fmt, exp, m) {
                                Ok(l) => {
                                    text.push_str(&l);
                                    text.push('\n');
                                }
                                Err(e) => {
                                    text.push_str(&format!("U {exp} boundary {e}\n"));
                                    fails.push(e);
                                }
                            }
                        }
                        if stop_early && !fails.is_empty() {
                            stop.store(true, AO::Relaxed);
                        }
                        *results[i].lock().unwrap() = Some((text, fails, [s.points, s.classes, s.reps]));
                    }
                });
            }
        });
        let mut body = String::new();
        let mut fails = Vec::new();
        let mut tot = [0u64; 3];
        let mut block = String::new();
        let mut block_lo = 0u32;
        let mut bh = FNV0;
        let mut bt = [0u64; 3];
        for (i, r) in results.into_iter().enumerate() {
            let Some((text, f, t)) = r.into_inner().unwrap() else {
                fails.push(format!("exponent {} not derived", jobs[i]));
                continue;
            };
            fails.extend(f);
            for j in 0..3 {
                tot[j] += t[j];
                bt[j] += t[j];
            }
            if fmt == Fmt::F64 {
                body.push_str(&text);
                continue;
            }
            // float80: fold E and I lines of a block into one X line, keep the rest
            for line in text.lines() {
                if line.starts_with("E ") || line.starts_with("I ") {
                    fnv(&mut bh, line);
                    fnv(&mut bh, "\n");
                } else {
                    block.push_str(line);
                    block.push('\n');
                }
            }
            let exp = jobs[i];
            if (exp + 1) % F80_BLOCK == 0 || exp == fmt.max_exp() {
                let _ = writeln!(body, "X {block_lo}..{exp} pts={} cls={} reps={} h={bh:016x}", bt[0], bt[1], bt[2]);
                body.push_str(&block);
                block.clear();
                block_lo = exp + 1;
                bh = FNV0;
                bt = [0; 3];
            }
        }
        let _ = writeln!(
            body,
            "T exponents={} points={} classes={} reps={} unclosed={}",
            jobs.len(),
            tot[0],
            tot[1],
            tot[2],
            fails.len()
        );
        (head + &body, fails)
    }

    fn file(fmt: Fmt) -> &'static str {
        match fmt {
            Fmt::F64 => "swiftdtoa_f64.cert",
            Fmt::F80 => "swiftdtoa_f80.cert",
        }
    }

    /// Mutations of the binary64 model: (id, description).
    pub const MUTATIONS: [(u8, &str); 6] = [
        (1, "power-of-ten upper bound not widened"),
        (2, "last digit adjusted without the two-candidates guard"),
        (3, "skew not halved"),
        (4, "normalized to eight integer digits"),
        (5, "half-ulp doubled"),
        (6, "decimal exponent estimate one too low"),
    ];

    pub fn run(args: &[String]) -> bool {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let words = ["f64", "f80", "all"];
        let fmts: Vec<Fmt> = if args.iter().skip(1).any(|a| a == "f80") {
            vec![Fmt::F80]
        } else if args.iter().skip(1).any(|a| a == "all") {
            vec![Fmt::F64, Fmt::F80]
        } else {
            vec![Fmt::F64]
        };
        let dir = args.iter().skip(1).find(|a| !words.contains(&a.as_str())).map(String::as_str).unwrap_or("proofs");
        match args.first().map(String::as_str) {
            Some("model") => {
                use std::io::{BufRead, Write as _};
                let stdin = std::io::stdin();
                let out = std::io::stdout();
                let mut out = std::io::BufWriter::new(out.lock());
                for line in stdin.lock().lines() {
                    let line = line.expect("stdin");
                    let r = model_line(&line).unwrap_or_else(|| String::from("special"));
                    let _ = writeln!(out, "{r}");
                }
                true
            }
            Some("gen") | Some("check") => {
                let generate = args[0] == "gen";
                let mut ok = true;
                for fmt in fmts {
                    let t0 = std::time::Instant::now();
                    let (text, fails) = derive(fmt, 0, threads, false);
                    let path = Path::new(dir).join(file(fmt));
                    let summary = text.lines().last().unwrap_or("").to_string();
                    if generate {
                        std::fs::write(&path, &text).expect("write certificate");
                        println!("{}: {summary} ({:.1} s)", path.display(), t0.elapsed().as_secs_f64());
                    } else {
                        let stored = std::fs::read_to_string(&path).unwrap_or_default();
                        if stored != text {
                            println!("{}: re-derived text differs from the stored certificate", path.display());
                            ok = false;
                        } else {
                            println!("{}: re-derived byte for byte, {summary} ({:.1} s)", path.display(), t0.elapsed().as_secs_f64());
                        }
                    }
                    if fmt == Fmt::F64 && !fails.is_empty() {
                        for f in fails.iter().take(10) {
                            println!("  {f}");
                        }
                        ok = false;
                    }
                }
                ok
            }
            Some("points") => {
                // every input the certificate runs through the model (gap
                // representatives, window points, class representatives,
                // boundaries; the brute-forced subnormals every 97th)
                use std::io::Write as _;
                let fmt = fmts[0];
                let exps: Vec<u32> = (0..=fmt.max_exp()).collect();
                let next = AtomicUsize::new(0);
                let outs: Vec<Mutex<Vec<u64>>> = exps.iter().map(|_| Mutex::new(Vec::new())).collect();
                std::thread::scope(|sc| {
                    for _ in 0..threads {
                        sc.spawn(|| loop {
                            let i = next.fetch_add(1, AO::Relaxed);
                            if i >= exps.len() {
                                break;
                            }
                            let exp = exps[i];
                            let (c_lo, c_hi) = if exp == 0 {
                                (if fmt == Fmt::F64 { F64_SUB_BRUTE } else { F80_SUB_BRUTE }, fmt.hidden() - 1)
                            } else {
                                (fmt.hidden() + 1, if fmt == Fmt::F64 { (1u64 << 53) - 1 } else { u64::MAX })
                            };
                            let mut v = section(fmt, exp, c_lo, c_hi, 0).inputs;
                            if exp == 0 {
                                let hi = if fmt == Fmt::F64 { F64_SUB_BRUTE } else { F80_SUB_BRUTE };
                                v.extend((1..hi).step_by(if fmt == Fmt::F64 { 97 } else { 1 }));
                            } else {
                                v.push(fmt.hidden());
                            }
                            *outs[i].lock().unwrap() = v;
                        });
                    }
                });
                let out = std::io::stdout();
                let mut out = std::io::BufWriter::new(out.lock());
                for (i, v) in outs.into_iter().enumerate() {
                    for c in v.into_inner().unwrap() {
                        let _ = writeln!(out, "{}", input_line(fmt, exps[i], c));
                    }
                }
                true
            }
            Some("one") => {
                // one section, for inspection: one f64|f80 EXP
                let fmt = if args.get(1).map(String::as_str) == Some("f80") { Fmt::F80 } else { Fmt::F64 };
                let exp: u32 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1075);
                let t0 = std::time::Instant::now();
                let (c_lo, c_hi) = if exp == 0 {
                    (if fmt == Fmt::F64 { F64_SUB_BRUTE } else { F80_SUB_BRUTE }, fmt.hidden() - 1)
                } else {
                    (fmt.hidden() + 1, if fmt == Fmt::F64 { (1u64 << 53) - 1 } else { u64::MAX })
                };
                let s = section(fmt, exp, c_lo, c_hi, 0);
                print!("{}", s.text);
                if exp > 0 {
                    println!("{:?}", boundary(fmt, exp, 0));
                }
                println!("{:.3} s", t0.elapsed().as_secs_f64());
                s.fail.is_none()
            }
            Some("mutate") => {
                let mut ok = true;
                for (m, what) in MUTATIONS {
                    let (_, fails) = derive(Fmt::F64, m, threads, true);
                    if fails.is_empty() {
                        println!("mutation {m} ({what}): NOT rejected");
                        ok = false;
                    } else {
                        println!("mutation {m} ({what}): rejected, {}", fails[0]);
                    }
                }
                ok
            }
            _ => {
                eprintln!("swiftdtoa-cert needs model, gen, check or mutate");
                false
            }
        }
    }
}

#[cfg(feature = "std")]
pub use run_std::{derive, run};

/// One line of model output for the link harnesses: the text each version
/// prints, then the arithmetic events (`-` when none).
pub fn model_line(line: &str) -> Option<String> {
    let mut it = line.split_whitespace();
    let kind = it.next()?;
    let (c, s) = match kind {
        "f64" => {
            let bits = u64::from_str_radix(it.next()?, 16).ok()?;
            (swiftdtoa::model64(bits, Version::C624), swiftdtoa::model64(bits, Version::Swift643))
        }
        "f80" => {
            let se = u16::from_str_radix(it.next()?, 16).ok()?;
            let sig = u64::from_str_radix(it.next()?, 16).ok()?;
            (swiftdtoa::model80(se, sig, Version::C624), swiftdtoa::model80(se, sig, Version::Swift643))
        }
        _ => return None,
    };
    let (c, s) = (c?, s?);
    let ev = |o: &swiftdtoa::Out| {
        let e = o.events;
        let mut v: Vec<&str> = Vec::new();
        if e.wrap256 {
            v.push("wrap256");
        }
        if e.wrap128 {
            v.push("wrap128");
        }
        if e.bad_shift {
            v.push("bad_shift");
        }
        if e.pow_wrap {
            v.push("pow_wrap");
        }
        if v.is_empty() { String::from("-") } else { v.join(",") }
    };
    Some(format!("{} {} {}", c.text(), s.text(), ev(&c)))
}
