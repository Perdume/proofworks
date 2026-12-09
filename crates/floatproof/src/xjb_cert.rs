//! Per-exponent certificate that the xjb model ([`crate::xjb`]) chooses the
//! shortest, closest, ties-to-even decimal for every finite f64 and f32.
//!
//! The argument is the one of [`crate::cert`] (PROOF.md), restated over a
//! small [`Kernel`] interface so that it covers xjb's two regular paths:
//!
//! * f64: `Q = floor(c * (pow10 << h7) / 2^73)`, fraction `dot_one` of
//!   `F = 64` bits, `up`, `down` and `one` as in zmij but with xjb's table,
//!   `h7` and offset 9;
//! * f32: `Q = floor(c * (pow10 << h37) / 2^64)`, `F = 36`, and a last digit
//!   `floor((5 * dot + 2^34 - 7 + (dot >> 32)) / 2^35)` (x64) or
//!   `floor((10 * dot + 2^35 - 7 + (dot >> 32)) / 2^36)` (aarch64), whose
//!   bias depends on `dot`.
//!
//! The model side's cuts are not written down by hand: each decision is a
//! monotone step function of the fraction (`up` and the digit never decrease
//! as `dot` grows, `down` never increases; the only exception is the single
//! f64 fraction `2^62`, which gets its own pair of cuts), so its steps are
//! found by bisection on the model itself. `tools/check_xjb_cert.py` computes
//! the same steps in closed form and must print the same bytes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::bigint::{Big, count_mod_window, solve_mod_window};
use crate::cert::{Frac, LIMIT, LIMIT_RESIDUES, Outcome, RADIUS, inv_mod, spec_outcome};
use crate::reference::{Decimal, ratio, shortest};
use crate::xjb::{self, Arch, Decision, Raw, Regular32, Regular64, Tables, Variant};

/// One binade of a regular path, as the certificate sees it.
pub trait Kernel {
    /// Bits of the fraction `F`.
    fn frac_bits(&self) -> u32;
    /// Value = sig * 2^e.
    fn bin_exp(&self) -> i32;
    /// The integral part counts units of 10^(k+1).
    fn dec_exp(&self) -> i32;
    /// `(M, S)` with `Q = floor(sig * M / 2^S)`, `integral = Q >> F`.
    fn scale(&self) -> (Big, u32);
    /// The model's `(integral, fraction)` for one significand, by its own arithmetic.
    fn product(&self, sig: u64) -> (u64, u64);
    fn decide(&self, fraction: u64, even: bool) -> Decision;
    /// The digit without special-cased fractions (monotone in the fraction).
    fn plain_digit(&self, fraction: u64) -> u8;
    /// Fractions whose digit is overridden.
    fn specials(&self) -> Vec<u64>;
    fn half_ulp_base(&self) -> u64;
    /// Range conditions the per-binade argument relies on.
    fn preconditions(&self, s_lo: u64, s_hi: u64) -> Vec<String>;
    fn to_decimal(&self, sig: u64) -> Raw;
    /// `shift=` and `pow10=` of the E line.
    fn constants(&self) -> String;
}

impl Kernel for Regular64 {
    fn frac_bits(&self) -> u32 {
        64
    }
    fn bin_exp(&self) -> i32 {
        self.q
    }
    fn dec_exp(&self) -> i32 {
        self.k
    }
    fn scale(&self) -> (Big, u32) {
        let p = Big::from_u64(self.pow10_hi).shl(64).add(&Big::from_u64(self.pow10_lo));
        (p.shl(self.h7), 73)
    }
    fn product(&self, sig: u64) -> (u64, u64) {
        Regular64::product(self, sig)
    }
    fn decide(&self, fraction: u64, even: bool) -> Decision {
        Regular64::decide(self, fraction, even)
    }
    fn plain_digit(&self, fraction: u64) -> u8 {
        let c4 = if xjb::MUTATION.load(core::sync::atomic::Ordering::Relaxed) == 1 { 1u64 << 63 } else { (1u64 << 63) + 6 };
        ((fraction as u128 * 10 + c4 as u128) >> 64) as u8
    }
    fn specials(&self) -> Vec<u64> {
        alloc::vec![1u64 << 62]
    }
    fn half_ulp_base(&self) -> u64 {
        Regular64::half_ulp_base(self)
    }
    fn preconditions(&self, _s_lo: u64, s_hi: u64) -> Vec<String> {
        let mut v = Vec::new();
        if self.h7 > 10 || (s_hi as u128) << self.h7 >= 1u128 << 64 {
            v.push(format!("h7 = {} out of range", self.h7));
        }
        let k_arm = xjb::compute_k_double(self.exp as i64 - 1075, Arch::Aarch64) as i32;
        if k_arm != self.k {
            v.push(format!("aarch64 k {k_arm} != x64 k {}", self.k));
        }
        v
    }
    fn to_decimal(&self, sig: u64) -> Raw {
        Regular64::to_decimal(self, sig)
    }
    fn constants(&self) -> String {
        format!("shift={} pow10={:016x}{:016x}", self.h7, self.pow10_hi, self.pow10_lo)
    }
}

impl Kernel for Regular32 {
    fn frac_bits(&self) -> u32 {
        36
    }
    fn bin_exp(&self) -> i32 {
        self.q
    }
    fn dec_exp(&self) -> i32 {
        self.k
    }
    fn scale(&self) -> (Big, u32) {
        (Big::from_u64(self.pow10).shl(self.h37), 64)
    }
    fn product(&self, sig: u64) -> (u64, u64) {
        Regular32::product(self, sig)
    }
    fn decide(&self, fraction: u64, even: bool) -> Decision {
        Regular32::decide(self, fraction, even)
    }
    fn plain_digit(&self, fraction: u64) -> u8 {
        xjb::digit32(fraction, self.arch)
    }
    fn specials(&self) -> Vec<u64> {
        Vec::new()
    }
    fn half_ulp_base(&self) -> u64 {
        Regular32::half_ulp_base(self)
    }
    fn preconditions(&self, s_lo: u64, s_hi: u64) -> Vec<String> {
        let mut v = Vec::new();
        if !(1..=65).contains(&self.h37) || (s_hi as u128) << self.h37 >= 1u128 << 64 {
            v.push(format!("h37 = {} out of range", self.h37));
            return v;
        }
        let h = self.half_ulp_base() + 1;
        if h >= 1 << 36 {
            v.push(String::from("half_ulp >= 2^36"));
        }
        // hi64 - half_ulp must not wrap and hi64 + half_ulp must not overflow.
        if self.hi64(s_lo) < h {
            v.push(format!("hi64 may be below half_ulp at sig {s_lo:#x}"));
        }
        if self.hi64(s_hi) as u128 + h as u128 >= 1u128 << 64 {
            v.push(String::from("hi64 + half_ulp may overflow"));
        }
        let k_arm = xjb::compute_k_float(self.q as i64, Arch::Aarch64) as i32;
        if k_arm != self.k {
            v.push(format!("aarch64 k {k_arm} != x64 k {}", self.k));
        }
        v
    }
    fn to_decimal(&self, sig: u64) -> Raw {
        Regular32::to_decimal(self, sig)
    }
    fn constants(&self) -> String {
        format!("shift={} pow10={:016x}", self.h37, self.pow10)
    }
}

/// The model's outcome for a fraction, parity and integral offset `w`
/// (`integral = n + w`).
pub fn model_outcome<K: Kernel + ?Sized>(kern: &K, fraction: u64, even: bool, w: i64) -> Outcome {
    let d = kern.decide(fraction, even);
    if d.round_up || d.round_down { Outcome::Coarse(w + d.round_up as i64) } else { Outcome::Fine(10 * w + d.digit as i64) }
}

/// Every place where one of the model's decisions changes, as `t - 1/2`.
pub fn model_cuts<K: Kernel + ?Sized>(kern: &K) -> Vec<Frac> {
    // Each predicate is false then true over the fractions 0..=last (last = 2^F - 1).
    let f = kern.frac_bits();
    let last = if f == 64 { u64::MAX } else { (1u64 << f) - 1 };
    let search = |p: &dyn Fn(u64) -> bool| -> Option<u64> {
        if !p(last) {
            return None;
        }
        if p(0) {
            return Some(0);
        }
        let (mut lo, mut hi) = (0u64, last);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if p(mid) { hi = mid } else { lo = mid }
        }
        Some(hi)
    };
    let mut ts: Vec<u64> = Vec::new();
    for even in [false, true] {
        ts.extend(search(&|x| kern.decide(x, even).round_up));
        ts.extend(search(&|x| !kern.decide(x, even).round_down));
    }
    for j in 1..=10u8 {
        ts.extend(search(&|x| kern.plain_digit(x) >= j));
    }
    let mut cuts: Vec<Frac> = ts.into_iter().filter(|&t| t > 0).map(|t| Frac::half_below(&Big::from_u64(t))).collect();
    for s in kern.specials() {
        cuts.push(Frac::half_below(&Big::from_u64(s)));
        cuts.push(Frac::half_below(&Big::from_u64(s + 1)));
    }
    cuts
}

/// One certificate section.
pub struct Section {
    pub text: String,
    pub failures: Vec<String>,
    pub sigs: u64,
    pub classes: u64,
    pub class_sigs: Big,
    pub gaps: u64,
}

/// Derive the lines of one binade for significands `[s_lo, s_hi]`.
pub fn section<K: Kernel + ?Sized>(kern: &K, s_lo: u64, s_hi: u64, tag: &str) -> Section {
    let f = kern.frac_bits();
    let two_f = Big::pow2(f);
    let e = kern.bin_exp();
    let k = kern.dec_exp();
    let mut failures: Vec<String> = kern.preconditions(s_lo, s_hi).into_iter().map(|m| format!("{tag}: {m}")).collect();
    let mut text = String::new();

    // 10^k <= 2^e < 10^(k+1).
    let (pn, pd) = ratio(&Big::one(), e, 0);
    let (ln, ld) = ratio(&Big::one(), 0, k);
    let (hn, hd) = ratio(&Big::one(), 0, k + 1);
    if !(ln.mul(&pd) <= pn.mul(&ld) && pn.mul(&hd) < hn.mul(&pd)) {
        failures.push(format!("{tag}: 10^{k} <= 2^{e} < 10^{} fails", k + 1));
    }

    // 2^e / 10^(k+1) = N / D in lowest terms.
    let a2 = e - (k + 1);
    let a5 = -(k + 1);
    let mut nn = Big::one();
    let mut dd = Big::one();
    if a2 >= 0 {
        nn = nn.shl(a2 as u32)
    } else {
        dd = dd.shl((-a2) as u32)
    }
    if a5 >= 0 {
        nn = nn.mul(&Big::pow(5, a5 as u32))
    } else {
        dd = dd.mul(&Big::pow(5, (-a5) as u32))
    }
    let (m, s) = kern.scale();
    // kappa = (N * 2^(F+S) - M * D) / (D * 2^S): Y - sig * M / 2^S = sig * kappa.
    let a = nn.shl(f + s);
    let b = m.mul(&dd);
    let kden = dd.shl(s);
    let (kneg, kabs) = if a >= b { (false, a.sub(&b)) } else { (true, b.sub(&a)) };
    let dmax = kabs.mul_u64(s_hi);
    if dmax >= kden || !failures.is_empty() {
        failures.push(format!("{tag}: |s_max * kappa| >= 1 or preconditions fail"));
        let text = format!("E {tag} e={e} k={k} {} UNBOUNDED\n", kern.constants());
        return Section { text, failures, sigs: 0, classes: 0, class_sigs: Big::zero(), gaps: 0 };
    }
    let margin = if kabs.is_zero() { String::from("exact") } else { format!("{}", kden.bits() as i64 - dmax.bits() as i64) };

    let delta = Frac::new(nn.shl(f - 1), dd.clone());
    let mut cuts = model_cuts(kern);
    cuts.push(delta.clone());
    cuts.push(Frac::new(two_f.mul(&dd).sub(&delta.n), dd.clone()));
    for j in 0..10u64 {
        cuts.push(Frac::new(two_f.mul_u64(2 * j + 1), Big::from_u64(20)));
    }
    cuts.push(Frac::int(Big::zero()));
    cuts.push(Frac::int(two_f.clone()));
    cuts.sort();
    cuts.dedup();

    let mut gaps = 0u64;
    for w in cuts.windows(2) {
        let (ca, cb) = (&w[0], &w[1]);
        if cb.minus_sat(2 * RADIUS) <= *ca {
            continue;
        }
        gaps += 1;
        let rep = ca.floor().add_u64(2);
        let fr = rep.to_u64().unwrap();
        for even in [false, true] {
            let mo = model_outcome(kern, fr, even, 0);
            let so = spec_outcome(&Frac::int(rep.clone()), &delta, &two_f, even);
            if mo != so {
                failures.push(format!("{tag}: gap at {fr:#x} even={even}: model {mo:?} spec {so:?}"));
            }
        }
    }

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
                let (got, defect) = xjb::interpret(kern.to_decimal(sig));
                let want = shortest(sig, e, false);
                let _ = writeln!(body, "S {tag} {sig:#x} {}e{}", want.digits, want.exp);
                if got != want || defect.is_some() {
                    failures.push(format!("{tag} sig {sig:#x}: model {got:?} {defect:?} reference {want:?}"));
                }
                sigs += 1;
            }
            continue;
        }
        let ny = yhi.sub(&ylo).add_u64(1);
        if ny > Big::from_u64(LIMIT_RESIDUES) {
            failures.push(format!("{tag}: window with {count} sigs over {ny} residues unresolved"));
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
                let d_first = Frac::new(kabs.mul(&first), kden.clone());
                let d_last = Frac::new(kabs.mul(&last), kden.clone());
                let off = two_f.clone();
                let xs = Frac::new(x.n.add(&off.mul(&x.d)), x.d.clone());
                let sub = |a: &Frac, b: &Frac| Frac::new(a.n.mul(&b.d).sub(&b.n.mul(&a.d)), a.d.mul(&b.d));
                let add = |a: &Frac, b: &Frac| Frac::new(a.n.mul(&b.d).add(&b.n.mul(&a.d)), a.d.mul(&b.d));
                let (lo_v, hi_v) =
                    if !kneg { (sub(&xs, &d_last).floor(), sub(&xs, &d_first).floor()) } else { (add(&xs, &d_first).floor(), add(&xs, &d_last).floor()) };
                assert!(hi_v.sub(&lo_v) <= Big::from_u64(2), "error bound violated");
                let mut outcomes = String::new();
                for &odd in &parities {
                    let so = spec_outcome(&x, &delta, &two_f, !odd);
                    let mut v = lo_v.clone();
                    while v <= hi_v {
                        let (wq, fr) = v.divrem(&two_f);
                        let w = wq.to_u64().unwrap() as i64 - 1;
                        let mo = model_outcome(kern, fr.to_u64().unwrap(), !odd, w);
                        if mo != so {
                            failures.push(format!("{tag}: class y={y} odd={odd} frac={fr}: model {mo:?} spec {so:?}"));
                        }
                        v = v.add_u64(1);
                    }
                    let rep = if first.is_odd() == odd { first.clone() } else { first.add(&dd) };
                    let sig = rep.to_u64().unwrap();
                    let n = Big::from_u64(sig).mul(&nn).div(&dd).to_u64().unwrap();
                    let dec = match so {
                        Outcome::Coarse(c) => Decimal { digits: n + c as u64, exp: k + 1 },
                        Outcome::Fine(fd) => Decimal { digits: 10 * n + fd as u64, exp: k },
                    }
                    .normalized();
                    if dec != shortest(sig, e, false) {
                        failures.push(format!("{tag}: structural spec disagrees with reference at sig {sig:#x}"));
                    }
                    let tagc = match so {
                        Outcome::Coarse(c) => format!("C{c}"),
                        Outcome::Fine(d) => format!("F{d}"),
                    };
                    let _ = write!(outcomes, " {}{}", if odd { "odd:" } else { "even:" }, tagc);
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
        "E {tag} e={e} k={k} {} half_ulp={:#x} margin={margin}{} cuts={} gaps={gaps} windows={} sigs={sigs} classes={classes} class_sigs={class_sigs}",
        kern.constants(),
        kern.half_ulp_base(),
        if kneg { "(over)" } else { "" },
        cuts.len(),
        wins.len()
    );
    text.push_str(&body);
    Section { text, failures, sigs, classes, class_sigs, gaps }
}

/// Which certificate: the f64 path (both architectures and both files share
/// it) or the f32 path of one architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    F64,
    F32(Arch),
}

impl Which {
    pub const ALL: [Which; 3] = [Which::F64, Which::F32(Arch::X64), Which::F32(Arch::Aarch64)];
    pub fn file(self) -> &'static str {
        match self {
            Which::F64 => "xjb_f64.cert",
            Which::F32(Arch::X64) => "xjb_f32_x64.cert",
            Which::F32(Arch::Aarch64) => "xjb_f32_aarch64.cert",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Which::F64 => "f64",
            Which::F32(Arch::X64) => "f32 x64",
            Which::F32(Arch::Aarch64) => "f32 aarch64",
        }
    }
}

/// Sections of a certificate: (raw exponent, s_lo, s_hi, tag).
pub fn plan(which: Which) -> Vec<(u32, u64, u64, String)> {
    let (sb, max_raw, sub_lo) = match which {
        // xjb64 prints 2^-1074 from a fixed string; the regular path starts at 2.
        Which::F64 => (52u32, 2046u32, 2u64),
        Which::F32(_) => (23, 254, 1),
    };
    let mut v = alloc::vec![(0, sub_lo, (1u64 << sb) - 1, String::from("sub"))];
    for raw in 1..=max_raw {
        v.push((raw, (1u64 << sb) + 1, (1u64 << (sb + 1)) - 1, format!("{raw}")));
    }
    v
}

/// Derive one section of a plan entry.
pub fn plan_section(t: &Tables, which: Which, raw: u32, lo: u64, hi: u64, tag: &str) -> Section {
    match which {
        Which::F64 => section(&Regular64::new(t, raw, Arch::X64), lo, hi, tag),
        Which::F32(arch) => section(&Regular32::new(t, raw, arch), lo, hi, tag),
    }
}

/// The values outside the regular sections, checked one by one: powers of two
/// (`I raw digits e exp`, every file and architecture) and, for f64, the
/// fixed string of 2^-1074 (`V`).
pub fn tail_lines(t: &Tables, which: Which) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut failures = Vec::new();
    match which {
        Which::F64 => {
            for raw in 1..=2046u32 {
                let want = shortest(1 << 52, raw as i32 - 1075, raw > 1);
                let _ = writeln!(text, "I {raw} {}e{}", want.digits, want.exp);
                for arch in [Arch::X64, Arch::Aarch64] {
                    for variant in [Variant::Ftoa, Variant::Json] {
                        let (got, defect) = xjb::interpret(xjb::irregular64(t, raw, arch, variant));
                        if got != want || defect.is_some() {
                            failures.push(format!("irregular {raw} {arch:?} {variant:?}: model {got:?} {defect:?} reference {want:?}"));
                        }
                    }
                }
            }
            let want = shortest(1, -1074, false);
            let _ = writeln!(text, "V 0x1 {}e{}", want.digits, want.exp);
            if want != (Decimal { digits: 5, exp: -324 }) {
                failures.push(String::from("2^-1074: fixed string 5e-324 is not the shortest"));
            }
        }
        Which::F32(arch) => {
            for raw in 1..=254u32 {
                let want = shortest(1 << 23, raw as i32 - 150, raw > 1);
                let _ = writeln!(text, "I {raw} {}e{}", want.digits, want.exp);
                let (got, defect) = xjb::interpret(xjb::irregular32(t, raw, arch));
                if got != want || defect.is_some() {
                    failures.push(format!("irregular {raw} {arch:?}: model {got:?} {defect:?} reference {want:?}"));
                }
            }
        }
    }
    (text, failures)
}

/// The header of a certificate file.
pub fn header(which: Which) -> String {
    let what = match which {
        Which::F64 => "xjb64 regular path (ftoa.cpp, ftoa_json.cpp; x64 and aarch64)",
        Which::F32(Arch::X64) => "xjb32 regular path, x64 digit formula (ftoa.cpp, ftoa_json.cpp)",
        Which::F32(Arch::Aarch64) => "xjb32 regular path, aarch64 digit formula (ftoa.cpp, ftoa_json.cpp)",
    };
    format!(
        "# floatproof certificate v1: {what}\n\
         # xjb commit 455270ae07ebef7e260ea20bc3b626e207bc95c2 (github.com/xjb714/xjb, 2026-11-19)\n\
         # Derived by `floatproof xjb-cert gen`; re-derived by `floatproof xjb-cert check` and\n\
         # independently by tools/check_xjb_cert.py. Line kinds (see PROOF.md, section 9):\n\
         #   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n\
         #   S tag sig digits'e'exp   a significand near a decision cut, checked one by one\n\
         #   K tag y= first= count= ...  a residue class of significands settled together\n\
         #   I raw digits'e'exp   the power of two with that raw exponent, irregular branch\n\
         #   V bits digits'e'exp   a value printed from a fixed string\n"
    )
}

#[cfg(feature = "std")]
pub use cli::{derive, run};

#[cfg(feature = "std")]
mod cli {
    use super::*;
    use std::time::Instant;

    /// Derive a whole certificate on `threads` workers: (text, failures, summary).
    pub fn derive(which: Which, threads: usize) -> (String, Vec<String>, String) {
        let t = Tables::new();
        let plan = plan(which);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Option<Section>>> = plan.iter().map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= plan.len() {
                            break;
                        }
                        let (raw, lo, hi, tag) = &plan[i];
                        let s = plan_section(&t, which, *raw, *lo, *hi, tag);
                        *slots[i].lock().unwrap() = Some(s);
                    }
                });
            }
        });
        let mut text = header(which);
        let mut failures = Vec::new();
        let (mut sigs, mut classes, mut gaps) = (0u64, 0u64, 0u64);
        let mut class_sigs = Big::zero();
        for slot in &slots {
            let s = slot.lock().unwrap().take().unwrap();
            text.push_str(&s.text);
            failures.extend(s.failures);
            sigs += s.sigs;
            classes += s.classes;
            gaps += s.gaps;
            class_sigs = class_sigs.add(&s.class_sigs);
        }
        let (tail, tail_fail) = tail_lines(&t, which);
        text.push_str(&tail);
        failures.extend(tail_fail);
        let pow2 = if which == Which::F64 { 2046 } else { 254 };
        let summary = format!(
            "{}: {} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, \
             {classes} residue classes covering {class_sigs} significands, {pow2} powers of two, {} failures",
            which.name(),
            plan.len(),
            failures.len()
        );
        text.push_str(&format!("T {summary}\n"));
        (text, failures, summary)
    }

    /// `floatproof xjb-cert gen|check|mutate [DIR]`; returns success.
    pub fn run(args: &[String]) -> bool {
        let sub = args.first().map(String::as_str).unwrap_or("");
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        match sub {
            "gen" | "check" => {
                let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs"));
                let mut ok = true;
                for which in Which::ALL {
                    let t = Instant::now();
                    let (text, failures, summary) = derive(which, threads);
                    for f in failures.iter().take(20) {
                        println!("  FAIL {f}");
                    }
                    let path = format!("{dir}/{}", which.file());
                    let fp = crate::cert::fingerprint(&text);
                    if sub == "gen" {
                        std::fs::write(&path, &text).expect("write certificate");
                        println!("{summary} -> {path} ({:.1}s, fnv {fp:016x})", t.elapsed().as_secs_f64());
                    } else {
                        let same = std::fs::read_to_string(&path).unwrap_or_default() == text;
                        println!(
                            "{summary}; stored {path} {} ({:.1}s, fnv {fp:016x})",
                            if same { "matches byte for byte" } else { "DIFFERS" },
                            t.elapsed().as_secs_f64()
                        );
                        ok &= same;
                    }
                    ok &= failures.is_empty();
                }
                ok
            }
            "mutate" => {
                let mut caught = 0;
                for (i, what) in xjb::MUTATIONS.iter().enumerate() {
                    xjb::MUTATION.store(i as u8 + 1, std::sync::atomic::Ordering::Relaxed);
                    let mut parts = Vec::new();
                    let mut any = false;
                    for which in Which::ALL {
                        let n = std::panic::catch_unwind(|| derive(which, threads).1.len()).unwrap_or(usize::MAX);
                        any |= n > 0;
                        parts.push(format!("{} {}", which.name(), if n == usize::MAX { String::from("panic") } else { n.to_string() }));
                    }
                    println!("mutation {}: {what}: failures {}", i + 1, parts.join(", "));
                    caught += any as usize;
                }
                xjb::MUTATION.store(0, std::sync::atomic::Ordering::Relaxed);
                println!("{caught}/{} injected defects rejected", xjb::MUTATIONS.len());
                caught == xjb::MUTATIONS.len()
            }
            _ => {
                eprintln!("usage: floatproof xjb-cert gen|check|mutate [DIR]");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_is_floor_of_m_over_2s() {
        let t = Tables::new();
        let mut st = 7u64;
        for _ in 0..3000 {
            st ^= st << 13;
            st ^= st >> 7;
            st ^= st << 17;
            let r64 = Regular64::new(&t, 1 + (st % 2046) as u32, Arch::X64);
            let r32 = Regular32::new(&t, 1 + (st % 254) as u32, Arch::X64);
            for (kern, sig) in
                [(&r64 as &dyn Kernel, (st >> 11) & ((1u64 << 53) - 1) | (1 << 52)), (&r32 as &dyn Kernel, (st >> 7) & ((1u64 << 24) - 1) | (1 << 23))]
            {
                let (m, s) = kern.scale();
                let q = Big::from_u64(sig).mul(&m).shr(s);
                let (i, fr) = kern.product(sig);
                let f = kern.frac_bits();
                assert_eq!(q.shr(f), Big::from_u64(i));
                assert_eq!(q.low_bits(f), Big::from_u64(fr));
            }
        }
    }

    #[test]
    fn decisions_are_monotone_in_the_fraction() {
        // The bisection in `model_cuts` relies on this; sample it densely
        // around every cut it finds and at random points.
        let t = Tables::new();
        for kern in [
            &Regular64::new(&t, 1075, Arch::X64) as &dyn Kernel,
            &Regular64::new(&t, 1, Arch::X64),
            &Regular32::new(&t, 150, Arch::X64),
            &Regular32::new(&t, 0, Arch::Aarch64),
        ] {
            let f = kern.frac_bits();
            let mut st = 99u64;
            let mut pts: Vec<u64> = (0..20000)
                .map(|_| {
                    st ^= st << 13;
                    st ^= st >> 7;
                    st ^= st << 17;
                    if f == 64 { st } else { st & ((1 << f) - 1) }
                })
                .collect();
            for c in model_cuts(kern) {
                let t0 = c.ceil().to_u64().unwrap();
                for d in 0..8 {
                    pts.push(t0.saturating_sub(4) + d);
                }
            }
            pts.sort();
            for w in pts.windows(2) {
                let (a, b) = (w[0], w[1]);
                for even in [false, true] {
                    let (da, db) = (kern.decide(a, even), kern.decide(b, even));
                    assert!(!da.round_up || db.round_up);
                    assert!(da.round_down || !db.round_down);
                }
                assert!(kern.plain_digit(a) <= kern.plain_digit(b));
            }
        }
    }

    #[test]
    fn a_few_sections_certify() {
        let t = Tables::new();
        for which in Which::ALL {
            for (raw, lo, hi, tag) in plan(which).into_iter().filter(|p| [0, 1, 150, 1075, 2046].contains(&p.0)) {
                let s = plan_section(&t, which, raw, lo, hi, &tag);
                assert!(s.failures.is_empty(), "{which:?} {tag}: {:?}", s.failures);
            }
        }
    }
}
