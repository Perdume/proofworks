//! Per-exponent certificate that the zmij model is exact for every finite
//! input of a width (f64 or f32).
//!
//! For one binary exponent `e` the regular path sees `sig * 2^e` and reads
//! `Q = floor(sig * M / 2^S)` as `integral = Q >> F`, `fractional = Q mod 2^F`.
//! The exact counterpart is `Y = sig * 2^e / 10^(k+1) * 2^F = n * 2^F + x`.
//!
//! 1. `|Y - Q| < 2` for every `sig` of the binade, because `Y - sig*M/2^S =
//!    sig * kappa` with `|s_max * kappa| < 1` (checked exactly).
//! 2. zmij's three decisions are threshold functions of `(fractional, parity)`
//!    and the specification's are threshold functions of `(x, parity)` (lemma in
//!    PROOF.md: lower candidate round-trips iff `x < delta` or `x == delta` and
//!    even, upper iff `2^F - x < delta` or equal and even, else the nearest
//!    digit of `10x / 2^F`, ties to even, where `delta = 2^(e-1) / 10^(k+1) * 2^F`
//!    and `10^k <= 2^e < 10^(k+1)`, which is checked).
//! 3. Collect every threshold of either side ("cuts"). A significand whose `x`
//!    is more than 3 away from every cut has `fractional` in the same open gap
//!    between cuts as `x`, so both sides decide as they do at any point of that
//!    gap: one evaluation per gap and parity settles all of them.
//! 4. Significands with `x` within 3 of a cut are counted exactly with
//!    floor_sum over `sig * N mod D` (`2^e / 10^(k+1) = N / D`). Up to `LIMIT`
//!    of them are enumerated and run through the model and the big-integer
//!    reference one by one. Larger clusters occur only where `D` is small; then
//!    `x` takes a few exact values and each residue class is settled for every
//!    `fractional` that the error bound of step 1 allows.
//!
//! The certificate text records every number this derivation produces, so two
//! independent implementations (this file, `tools/check_cert.py`) must print
//! the same bytes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt::Write;

use crate::bigint::{Big, count_mod_window, first_mod_window_parity, solve_mod_window};
use crate::reference::{Decimal, ratio, shortest};
use crate::zmij::{self, Regular, Width};

/// Most significands a window may hold before it is handled by residue class.
pub const LIMIT: u64 = 256;
/// Most residues a clustered window may hold.
pub const LIMIT_RESIDUES: u64 = 64;
/// Window half-width around each cut, in units of 2^-F.
pub const RADIUS: u64 = 3;

/// A non-negative rational, compared by cross-multiplication.
#[derive(Clone, Debug)]
pub struct Frac {
    pub n: Big,
    pub d: Big,
}

impl Frac {
    pub fn new(n: Big, d: Big) -> Frac {
        Frac { n, d }
    }
    pub fn int(n: Big) -> Frac {
        Frac { n, d: Big::one() }
    }
    pub fn half_below(t: &Big) -> Frac {
        // t - 1/2 for t >= 1
        Frac { n: t.shl(1).sub_u64(1), d: Big::from_u64(2) }
    }
    pub fn plus(&self, k: u64) -> Frac {
        Frac { n: self.n.add(&self.d.mul_u64(k)), d: self.d.clone() }
    }
    pub fn minus_sat(&self, k: u64) -> Frac {
        let kd = self.d.mul_u64(k);
        if self.n <= kd { Frac::int(Big::zero()) } else { Frac { n: self.n.sub(&kd), d: self.d.clone() } }
    }
    pub fn floor(&self) -> Big {
        self.n.div(&self.d)
    }
    pub fn ceil(&self) -> Big {
        let (q, r) = self.n.divrem(&self.d);
        if r.is_zero() { q } else { q.add_u64(1) }
    }
}

impl PartialEq for Frac {
    fn eq(&self, o: &Frac) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Frac {}
impl PartialOrd for Frac {
    fn partial_cmp(&self, o: &Frac) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Frac {
    fn cmp(&self, o: &Frac) -> Ordering {
        self.n.mul(&o.d).cmp(&o.n.mul(&self.d))
    }
}

/// What a decision triple produces, relative to the exact `n`: `Coarse(c)` is
/// `(n + c) * 10^(k+1)`, `Fine(f)` is `(10n + f) * 10^k`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Coarse(i64),
    Fine(i64),
}

impl Outcome {
    fn tag(self) -> String {
        match self {
            Outcome::Coarse(c) => format!("C{c}"),
            Outcome::Fine(f) => format!("F{f}"),
        }
    }
}

/// zmij's outcome for a given `fractional`, parity and integral offset `w`
/// (`integral = n + w`).
pub fn model_outcome(reg: &Regular, fractional: u64, even: bool, w: i64) -> Outcome {
    let d = reg.decide(fractional, even);
    if d.round_up || d.round_down {
        Outcome::Coarse(w + d.round_up as i64)
    } else {
        Outcome::Fine(10 * w + d.digit as i64)
    }
}

/// The specification's outcome at exact fraction `x` (units of 2^-F).
pub fn spec_outcome(x: &Frac, delta: &Frac, two_f: &Big, even: bool) -> Outcome {
    let top = Frac::int(two_f.clone());
    // 2^F - x as a fraction over x.d
    let rest = Frac::new(top.n.mul(&x.d).sub(&x.n), x.d.clone());
    let lower = match x.cmp(delta) {
        Ordering::Less => true,
        Ordering::Equal => even,
        Ordering::Greater => false,
    };
    let upper = match rest.cmp(delta) {
        Ordering::Less => true,
        Ordering::Equal => even,
        Ordering::Greater => false,
    };
    assert!(!(lower && upper), "both coarse candidates round-trip");
    if lower {
        return Outcome::Coarse(0);
    }
    if upper {
        return Outcome::Coarse(1);
    }
    // nearest integer to 10x / 2^F, ties to even
    let num = x.n.mul_u64(10);
    let den = x.d.mul(two_f);
    let (q, r) = num.divrem(&den);
    let q = q.to_u64().unwrap() as i64;
    let twice_r = r.shl(1);
    let d = match twice_r.cmp(&den) {
        Ordering::Less => q,
        Ordering::Greater => q + 1,
        Ordering::Equal => {
            if q % 2 == 0 {
                q
            } else {
                q + 1
            }
        }
    };
    // Lemma: with 10^k <= 2^e the nearest k-grid point is a coarse candidate
    // whenever its digit would be 0 or 10, so a fine outcome has digit 1..=9.
    assert!((1..=9).contains(&d), "fine digit {d} outside 1..=9");
    Outcome::Fine(d)
}

/// Modular inverse of a mod m (gcd 1), by extended Euclid on unsigned values.
pub fn inv_mod(a: &Big, m: &Big) -> Big {
    if *m == Big::one() {
        return Big::zero();
    }
    let (mut r0, mut r1) = (a.rem(m), m.clone());
    let (mut s0, mut s1) = (Big::one(), Big::zero());
    while !r1.is_zero() {
        let (q, r) = r0.divrem(&r1);
        let t = q.mul(&s1).rem(m);
        let s2 = if s0 >= t { s0.sub(&t) } else { s0.add(m).sub(&t) };
        r0 = r1;
        r1 = r;
        s0 = s1;
        s1 = s2;
    }
    assert_eq!(r0, Big::one(), "not coprime");
    s0
}

/// `r = 2^e / 10^(k+1) = N / D` in lowest terms for a section's constants.
pub fn ratio_nd(reg: &Regular) -> (Big, Big) {
    let (e, k) = (reg.bin_exp, reg.dec_exp);
    let a2 = e - (k + 1);
    let a5 = -(k + 1);
    let mut nn = Big::one();
    let mut dd = Big::one();
    if a2 >= 0 { nn = nn.shl(a2 as u32) } else { dd = dd.shl((-a2) as u32) }
    if a5 >= 0 { nn = nn.mul(&Big::pow(5, a5 as u32)) } else { dd = dd.mul(&Big::pow(5, (-a5) as u32)) }
    (nn, dd)
}

/// Every threshold of either side in a section, sorted and deduplicated, and
/// the specification's `delta` (units of `2^-F`; PROOF.md section 4 step 1).
pub fn cuts(reg: &Regular, nn: &Big, dd: &Big) -> (Vec<Frac>, Frac) {
    let width = reg.width;
    let f = width.frac_bits();
    let two_f = Big::pow2(f);
    // delta = N * 2^(F-1) / D
    let delta = Frac::new(nn.shl(f - 1), dd.clone());
    let h0 = reg.half_ulp_base();
    let bias = width.digit_bias();
    let special = width.special_fraction();
    let mut cuts: Vec<Frac> = Vec::new();
    for even in [0u64, 1] {
        let h = h0 + even;
        cuts.push(Frac::half_below(&Big::from_u64(h)));
        cuts.push(Frac::half_below(&two_f.sub_u64(h)));
    }
    for j in 1..=10u64 {
        // first fractional with digit >= j: ceil((j*2^F - bias) / 10)
        let t = Frac::new(two_f.mul_u64(j).sub(&Big::from_u128(bias)), Big::from_u64(10)).ceil();
        cuts.push(Frac::half_below(&t));
    }
    cuts.push(Frac::half_below(&Big::from_u64(special)));
    cuts.push(Frac::half_below(&Big::from_u64(special + 1)));
    cuts.push(delta.clone());
    cuts.push(Frac::new(two_f.mul(&dd).sub(&delta.n), dd.clone()));
    for j in 0..10u64 {
        cuts.push(Frac::new(two_f.mul_u64(2 * j + 1), Big::from_u64(20)));
    }
    cuts.push(Frac::int(Big::zero()));
    cuts.push(Frac::int(two_f.clone()));
    cuts.sort();
    cuts.dedup();

    (cuts, delta)
}

/// One significand per (gap, parity) of a section whose exact fraction `x`
/// lies more than `RADIUS` from both ends of the gap (the significands the
/// gap evaluation of [`section`] stands for), found with
/// [`first_mod_window_parity`]. Returns the points and how many (gap, parity)
/// pairs hold no significand at all.
pub fn gap_points(width: Width, raw_exp: i32, s_lo: u64, s_hi: u64) -> (Vec<(u64, bool)>, u64) {
    let reg = Regular::new(width, raw_exp);
    let two_f = Big::pow2(width.frac_bits());
    let (nn, dd) = ratio_nd(&reg);
    let (cuts, _) = cuts(&reg, &nn, &dd);
    let n_mod = nn.rem(&dd);
    let (blo, bhi) = (Big::from_u64(s_lo), Big::from_u64(s_hi));
    let dm1 = dd.sub_u64(1);
    let mut out = Vec::new();
    let mut empty = 0;
    for w in cuts.windows(2) {
        let (ca, cb) = (&w[0], &w[1]);
        if cb.minus_sat(2 * RADIUS) <= *ca {
            continue;
        }
        // x = y * 2^F / D strictly inside (ca + RADIUS, cb - RADIUS)
        let a = ca.plus(RADIUS);
        let b = cb.minus_sat(RADIUS);
        let ylo = Frac::new(a.n.mul(&dd), a.d.mul(&two_f)).floor().add_u64(1);
        let yb = Frac::new(b.n.mul(&dd), b.d.mul(&two_f));
        let mut yhi = yb.ceil().sub_u64(1);
        if yhi > dm1 {
            yhi = dm1.clone();
        }
        for parity in [false, true] {
            if ylo > yhi {
                empty += 1;
                continue;
            }
            match first_mod_window_parity(&n_mod, &dd, &blo, &bhi, &ylo, &yhi, parity) {
                Some(sig) => out.push((sig.to_u64().unwrap(), !parity)),
                None => empty += 1,
            }
        }
    }
    (out, empty)
}

/// One certificate section: a binade (or the subnormal range) of one width.
pub struct Section {
    pub text: String,
    pub failures: Vec<String>,
    pub sigs: u64,
    pub classes: u64,
    pub class_sigs: Big,
    pub gaps: u64,
}

/// Derive the certificate lines for `raw_exp` and significands `[s_lo, s_hi]`.
pub fn section(width: Width, raw_exp: i32, s_lo: u64, s_hi: u64, tag: &str) -> Section {
    let reg = Regular::new(width, raw_exp);
    let f = width.frac_bits();
    let two_f = Big::pow2(f);
    let e = reg.bin_exp;
    let k = reg.dec_exp;
    let mut failures = Vec::new();
    let mut text = String::new();

    // Preconditions: 10^k <= 2^e < 10^(k+1); arithmetic stays in range.
    let (pn, pd) = ratio(&Big::one(), e, 0);
    let (ln, ld) = ratio(&Big::one(), 0, k);
    let (hn, hd) = ratio(&Big::one(), 0, k + 1);
    if !(ln.mul(&pd) <= pn.mul(&ld) && pn.mul(&hd) < hn.mul(&pd)) {
        failures.push(format!("raw {raw_exp}: 10^{k} <= 2^{e} < 10^{} fails", k + 1));
    }
    let shift_ok = match width {
        Width::F64 => reg.shift <= 7 && (s_hi as u128) << reg.shift < 1u128 << 64,
        Width::F32 => reg.shift <= 65 && reg.shift >= 2 && (s_hi as u128) << reg.shift < 1u128 << 64 && reg.pow10_hi() != u64::MAX,
    };
    if !shift_ok {
        failures.push(format!("raw {raw_exp}: shift {} out of range", reg.shift));
    }

    // r = 2^e / 10^(k+1) = N / D, reduced.
    let (nn, dd) = ratio_nd(&reg);
    // Model: Q = floor(sig * M / 2^S).
    let (m, s) = match width {
        Width::F64 => (Big::from_u128(reg.pow10).shl(reg.shift), 70u32),
        Width::F32 => (Big::from_u64(reg.pow10_hi() + 1).shl(reg.shift), 64u32),
    };
    // kappa = (A - B) / (D * 2^S), A = N * 2^(F+S), B = M * D.
    let a = nn.shl(f + s);
    let b = m.mul(&dd);
    let kden = dd.shl(s);
    let (kneg, kabs) = if a >= b { (false, a.sub(&b)) } else { (true, b.sub(&a)) };
    let dmax = kabs.mul_u64(s_hi);
    if dmax >= kden || !shift_ok {
        // Nothing below is sound without the error bound.
        failures.push(format!("raw {raw_exp}: |s_max * kappa| >= 1"));
        let text = format!("E {tag} e={e} k={k} shift={} UNBOUNDED\n", reg.shift);
        return Section { text, failures, sigs: 0, classes: 0, class_sigs: Big::zero(), gaps: 0 };
    }
    let margin = if kabs.is_zero() { String::from("exact") } else { format!("{}", kden.bits() as i64 - dmax.bits() as i64) };

    let (cuts, delta) = cuts(&reg, &nn, &dd);
    let h0 = reg.half_ulp_base();

    // Gaps between consecutive cuts wider than 2*RADIUS: one evaluation each.
    let mut gaps = 0u64;
    for w in cuts.windows(2) {
        let (ca, cb) = (&w[0], &w[1]);
        if cb.minus_sat(2 * RADIUS) <= *ca {
            continue;
        }
        gaps += 1;
        let rep = ca.floor().add_u64(2); // in (ca + 1, ca + 3], inside the gap
        let fr = rep.to_u64().unwrap();
        for even in [false, true] {
            let mo = model_outcome(&reg, fr, even, 0);
            let so = spec_outcome(&Frac::int(rep.clone()), &delta, &two_f, even);
            if mo != so {
                failures.push(format!("raw {raw_exp}: gap at {fr:#x} even={even}: model {mo:?} spec {so:?}"));
            }
        }
    }

    // Windows of radius RADIUS around every cut, merged.
    let mut wins: Vec<(Frac, Frac)> = Vec::new();
    for c in &cuts {
        let lo = c.minus_sat(RADIUS);
        let hi = core::cmp::min(c.plus(RADIUS), Frac::int(two_f.clone()));
        match wins.last_mut() {
            Some(last) if lo <= last.1 => {
                if hi > last.1 {
                    last.1 = hi;
                }
            }
            _ => wins.push((lo, hi)),
        }
    }

    let n_mod = nn.rem(&dd);
    let (blo, bhi) = (Big::from_u64(s_lo), Big::from_u64(s_hi));
    let mut sigs = 0u64;
    let mut classes = 0u64;
    let mut class_sigs = Big::zero();
    let mut body = String::new();
    for (lo, hi) in &wins {
        // y = sig*N mod D with y * 2^F / D in [lo, hi]
        let ylo = Frac::new(lo.n.mul(&dd), lo.d.mul(&two_f)).ceil();
        let mut yhi = Frac::new(hi.n.mul(&dd), hi.d.mul(&two_f)).floor();
        let dm1 = dd.sub_u64(1);
        if yhi > dm1 {
            yhi = dm1;
        }
        if ylo > yhi {
            continue;
        }
        let count = count_mod_window(&n_mod, &dd, &blo, &bhi, &ylo, &yhi);
        if count.is_zero() {
            continue;
        }
        if let Some(list) = solve_mod_window(&n_mod, &dd, &blo, &bhi, &ylo, &yhi, LIMIT as usize) {
            for sb in list {
                let sig = sb.to_u64().unwrap();
                let (got, defect) = zmij::interpret(reg.to_decimal(sig));
                let want = shortest(sig, e, false);
                let _ = writeln!(body, "S {tag} {sig:#x} {}e{}", want.digits, want.exp);
                if got != want || defect.is_some() {
                    failures.push(format!("raw {raw_exp} sig {sig:#x}: model {got:?} {defect:?} reference {want:?}"));
                }
                sigs += 1;
            }
            continue;
        }
        // Clustered window: settle residue classes.
        let ny = yhi.sub(&ylo).add_u64(1);
        if ny > Big::from_u64(LIMIT_RESIDUES) {
            failures.push(format!("raw {raw_exp}: window with {count} sigs over {ny} residues unresolved"));
            continue;
        }
        let inv = inv_mod(&n_mod, &dd);
        let mut y = ylo.clone();
        while y <= yhi {
            let s0 = y.mul(&inv).rem(&dd);
            let first = if s0 >= blo { s0 } else { s0.add(&blo.sub(&s0).add(&dd).sub_u64(1).div(&dd).mul(&dd)) };
            if first <= bhi {
                let cnt = bhi.sub(&first).div(&dd).add_u64(1);
                let last = first.add(&cnt.sub_u64(1).mul(&dd));
                let mut parities = alloc::vec![first.is_odd()];
                if cnt > Big::one() {
                    let second = first.add(&dd);
                    if second.is_odd() != first.is_odd() {
                        parities.push(second.is_odd());
                    }
                }
                let x = Frac::new(y.shl(f), dd.clone());
                // Y_model = Y - sig*kappa over the class; fractional = floor(x - Delta).
                let d_first = Frac::new(kabs.mul(&first), kden.clone());
                let d_last = Frac::new(kabs.mul(&last), kden.clone());
                // floor(x - Delta) for Delta between the extremes (sign of kappa).
                // Work in shifted integers: v = floor(x -/+ d) + 2^F to stay non-negative.
                let off = two_f.clone();
                let xs = Frac::new(x.n.add(&off.mul(&x.d)), x.d.clone());
                let lo_v; // smallest possible floor(x - Delta) + 2^F
                let hi_v;
                let sub = |a: &Frac, b: &Frac| Frac::new(a.n.mul(&b.d).sub(&b.n.mul(&a.d)), a.d.mul(&b.d));
                let add = |a: &Frac, b: &Frac| Frac::new(a.n.mul(&b.d).add(&b.n.mul(&a.d)), a.d.mul(&b.d));
                if !kneg {
                    lo_v = sub(&xs, &d_last).floor();
                    hi_v = sub(&xs, &d_first).floor();
                } else {
                    lo_v = add(&xs, &d_first).floor();
                    hi_v = add(&xs, &d_last).floor();
                }
                let mut outcomes = String::new();
                // |Delta| < 1 leaves at most three candidate values.
                assert!(hi_v.sub(&lo_v) <= Big::from_u64(2), "error bound violated");
                for &odd in &parities {
                    let so = spec_outcome(&x, &delta, &two_f, !odd);
                    let mut v = lo_v.clone();
                    while v <= hi_v {
                        let (wq, fr) = v.divrem(&two_f);
                        let w = wq.to_u64().unwrap() as i64 - 1;
                        let mo = model_outcome(&reg, fr.to_u64().unwrap(), !odd, w);
                        if mo != so {
                            failures.push(format!("raw {raw_exp}: class y={y} odd={odd} frac={fr}: model {mo:?} spec {so:?}"));
                        }
                        v = v.add_u64(1);
                    }
                    // Cross-check the structural specification with the reference.
                    let rep = if first.is_odd() == odd { first.clone() } else { first.add(&dd) };
                    let sig = rep.to_u64().unwrap();
                    let n = Big::from_u64(sig).mul(&nn).div(&dd).to_u64().unwrap();
                    let dec = match so {
                        Outcome::Coarse(c) => Decimal { digits: n + c as u64, exp: k + 1 },
                        Outcome::Fine(fd) => Decimal { digits: 10 * n + fd as u64, exp: k },
                    }
                    .normalized();
                    if dec != shortest(sig, e, false) {
                        failures.push(format!("raw {raw_exp}: structural spec disagrees with reference at sig {sig:#x}"));
                    }
                    let _ = write!(outcomes, " {}{}", if odd { "odd:" } else { "even:" }, so.tag());
                }
                let _ = writeln!(body, "K {tag} y={} first={} count={}{}", y.to_hex(), first.to_hex(), cnt, outcomes);
                classes += 1;
                class_sigs = class_sigs.add(&cnt);
            }
            y = y.add_u64(1);
        }
    }

    let _ = writeln!(
        text,
        "E {tag} e={e} k={k} shift={} pow10={:032x} half_ulp={h0:#x} margin={margin}{} cuts={} gaps={gaps} windows={} sigs={sigs} classes={classes} class_sigs={class_sigs}",
        reg.shift,
        reg.pow10,
        if kneg { "(over)" } else { "" },
        cuts.len(),
        wins.len()
    );
    text.push_str(&body);
    Section { text, failures, sigs, classes, class_sigs, gaps }
}

/// The irregular (power of two) values of a width, checked one by one.
pub fn irregular_lines(width: Width) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut failures = Vec::new();
    for raw in 1..=width.max_raw_exp() {
        let (got, defect) = zmij::interpret(zmij::irregular(width, raw));
        let q = raw - width.exp_offset();
        // raw 1 is regular in IEEE terms (no binade below halves the spacing).
        let want = shortest(1u64 << width.sig_bits(), q, raw > 1);
        let _ = writeln!(text, "I {raw} {}e{}", want.digits, want.exp);
        if got != want || defect.is_some() {
            failures.push(format!("irregular raw {raw}: model {got:?} {defect:?} reference {want:?}"));
        }
    }
    (text, failures)
}

/// The section list of a width: (raw_exp, s_lo, s_hi, tag).
pub fn plan(width: Width) -> Vec<(i32, u64, u64, String)> {
    let sb = width.sig_bits();
    let mut v = Vec::new();
    v.push((1, 1, (1u64 << sb) - 1, String::from("sub")));
    for raw in 1..=width.max_raw_exp() {
        v.push((raw, (1u64 << sb) + 1, (1u64 << (sb + 1)) - 1, format!("{raw}")));
    }
    v
}

/// FNV-1a 64 of the certificate text (a short fingerprint for logs).
pub fn fingerprint(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_product_is_floor_of_m_over_2s() {
        // The certificate's Q = floor(sig * M / 2^S) is what Regular::product splits.
        let mut st = 99u64;
        for width in [Width::F64, Width::F32] {
            for _ in 0..3000 {
                st ^= st << 13;
                st ^= st >> 7;
                st ^= st << 17;
                let raw = 1 + (st % width.max_raw_exp() as u64) as i32;
                let reg = Regular::new(width, raw);
                let sig = (st >> 11) & ((1u64 << (width.sig_bits() + 1)) - 1) | 1;
                let (m, s) = match width {
                    Width::F64 => (Big::from_u128(reg.pow10).shl(reg.shift), 70),
                    Width::F32 => (Big::from_u64(reg.pow10_hi() + 1).shl(reg.shift), 64),
                };
                let q = Big::from_u64(sig).mul(&m).shr(s);
                let (i, fr) = reg.product(sig);
                let f = width.frac_bits();
                assert_eq!(q.shr(f), Big::from_u64(i));
                assert_eq!(q.low_bits(f), Big::from_u64(fr));
            }
        }
    }

    #[test]
    fn a_few_sections_certify() {
        for (width, raw) in [(Width::F64, 1075), (Width::F64, 1), (Width::F64, 2046), (Width::F32, 150), (Width::F32, 1)] {
            for (r, lo, hi, tag) in plan(width).into_iter().filter(|p| p.0 == raw) {
                let s = section(width, r, lo, hi, &tag);
                assert!(s.failures.is_empty(), "{:?}", s.failures);
            }
        }
    }
}
