//! The 64-bit certificate `proofs/series64.cert`: every 64-bit claim of the series
//! that cannot be enumerated (56 day-of-week functions, the 64-bit fuzzy-century leap
//! test, the 64-bit ordinal algorithm with two shifts).
//!
//! [`generate`] runs the provers (closed form only). [`check`] re-derives the same
//! text but validates every class and piece by evaluating the production functions
//! (`dow_value`, `fuzzy_value`, `ordinal64_with`) at their ends, and it evaluates every
//! counterexample. `research/fastdate/joffe-series/check_series64.py` is an
//! independent Python implementation of both.

use super::affine::{self, AffineForm, Class};
use super::ord64::{self, OrdEra};
use super::{DowEntry, LeapEntry, Outcome, dow_table::DOW_TABLE, ordinal_ref};
use crate::dow::dow_value;
use crate::leap::fuzzy_value;
use crate::ordinal::{ORDINAL64, ORDINAL64_PUBLISHED, Ordinal64Params, ordinal64_with};
use crate::sha256::{self, Sha256};
use std::format;
use std::string::String;
use std::vec::Vec;

/// A function proved by [`affine`].
#[derive(Clone, Copy, Debug)]
pub enum Item {
    Dow(&'static DowEntry),
    Leap(&'static LeapEntry),
}

impl Item {
    pub fn name(&self) -> &'static str {
        match self {
            Item::Dow(e) => e.name,
            Item::Leap(e) => e.name,
        }
    }
    pub fn article(&self) -> &'static str {
        match self {
            Item::Dow(_) => "fast-day-of-week",
            Item::Leap(_) => "fast-leap-year",
        }
    }
    pub fn form(&self) -> AffineForm {
        match self {
            Item::Dow(e) => super::dow_affine(e).unwrap(),
            Item::Leap(e) => super::leap_affine(e).unwrap(),
        }
    }
    pub fn interval(&self, s: u64) -> (u128, u128) {
        match self {
            Item::Dow(e) => super::dow_interval(e, s),
            Item::Leap(e) => super::leap_interval(e, s),
        }
    }
    /// The production function's internal value `v` at `x`.
    pub fn value(&self, x: i128) -> u128 {
        match self {
            Item::Dow(e) => dow_value(&e.f, x as u64) as u128,
            Item::Leap(e) => match e.f {
                super::LeapFn::Fuzzy(k) => fuzzy_value(&k, x as u64) as u128,
                super::LeapFn::Huffner(_) => unreachable!(),
            },
        }
    }
    pub fn good(&self, x: i128) -> bool {
        match self {
            Item::Dow(e) => e.good(x),
            Item::Leap(e) => e.good(x),
        }
    }
    pub fn claim(&self) -> Option<(i128, i128)> {
        match self {
            Item::Dow(e) => Some(e.claim),
            Item::Leap(e) => e.claim,
        }
    }
}

/// The 64-bit items, in certificate order.
pub fn items64() -> Vec<Item> {
    let mut v: Vec<Item> = DOW_TABLE.iter().filter(|e| e.bits == 64).map(Item::Dow).collect();
    v.extend(super::LEAP_TABLE.iter().filter(|e| e.bits == 64 && super::leap_affine(e).is_some()).map(Item::Leap));
    v
}

/// 104-byte record: `s:u64, c:u128, d:i128, a:u128, b:u128, t_lo:i128, t_hi:i128` (LE).
pub fn class_bytes(c: &Class) -> [u8; 104] {
    let mut r = [0u8; 104];
    r[0..8].copy_from_slice(&c.s.to_le_bytes());
    r[8..24].copy_from_slice(&c.c.to_le_bytes());
    r[24..40].copy_from_slice(&c.d.to_le_bytes());
    r[40..56].copy_from_slice(&c.a.to_le_bytes());
    r[56..72].copy_from_slice(&c.b.to_le_bytes());
    r[72..88].copy_from_slice(&c.t_lo.to_le_bytes());
    r[88..104].copy_from_slice(&c.t_hi.to_le_bytes());
    r
}

fn hex(d: &[u8; 32]) -> String {
    let mut b = [0u8; 64];
    String::from(sha256::hex(d, &mut b))
}

fn iv(a: i128, b: i128) -> String {
    format!("{a}..={b}")
}

fn opt(x: Option<i128>) -> String {
    x.map_or("-".into(), |v| format!("{v}"))
}

/// Validates the classes of `item` against the production function; returns errors.
pub fn black_box(item: &Item, f: &AffineForm, r: &affine::Range, classes: &[Class]) -> Vec<String> {
    let mut err = Vec::new();
    let m2 = 1i128 << f.w;
    let p = f.p as i128;
    for c in classes {
        let si = c.s as i128;
        // class elements inside [lo, hi] must lie in the run
        if c.t_lo > c.t_min && p * (c.t_lo - 1) + si >= r.lo {
            err.push(format!("{} s={}: element below the run is inside the range", item.name(), c.s));
        }
        if c.t_hi < c.t_max && p * (c.t_hi + 1) + si <= r.hi {
            err.push(format!("{} s={}: element above the run is inside the range", item.name(), c.s));
        }
        if c.t_lo > c.t_hi {
            continue;
        }
        // both ends: production value equals the affine formula, output correct,
        // and both lifted values lie in the same lifted interval [a + k 2^w, b + k 2^w)
        let mut ks = Vec::new();
        for t in [c.t_lo, c.t_hi] {
            let x = p * t + si;
            let u = c.c as i128 + c.d * t;
            if item.value(x) as i128 != u.rem_euclid(m2) {
                err.push(format!("{} x={x}: value differs from c + d*t", item.name()));
            }
            if !item.good(x) {
                err.push(format!("{} x={x}: wrong output at a run end", item.name()));
            }
            let k = (u - c.a as i128).div_euclid(m2);
            if u - k * m2 >= c.b as i128 {
                err.push(format!("{} x={x}: run end outside [a, b)", item.name()));
            }
            ks.push(k);
        }
        // (an interval that is the whole circle has no edge to cross)
        if ks[0] != ks[1] && c.b - c.a != m2 as u128 {
            err.push(format!("{} s={}: run ends in different lifted intervals", item.name(), c.s));
        }
        // the slope: d = v(x + P) - v(x) mod 2^w, from the production function
        if c.t_lo < c.t_hi {
            let x = p * c.t_lo + si;
            let d = (item.value(x + p) as i128 - item.value(x) as i128).rem_euclid(m2);
            if d != c.d.rem_euclid(m2) {
                err.push(format!("{} s={}: slope differs", item.name(), c.s));
            }
        }
        if c.a != item.interval(c.s).0 || c.b != item.interval(c.s).1 {
            err.push(format!("{} s={}: interval differs", item.name(), c.s));
        }
    }
    for x in [r.fail_below, r.fail_above].into_iter().flatten() {
        if item.good(x) {
            err.push(format!("{} x={x}: claimed counterexample is correct", item.name()));
        }
    }
    err
}

/// One `[function ...]` section and its outcome.
pub fn affine_section(item: &Item, check: bool, errors: &mut Vec<String>) -> (String, Outcome) {
    let f = item.form();
    let (r, classes) = affine::prove(&f, |s| item.interval(s));
    if check {
        errors.extend(black_box(item, &f, &r, &classes));
    }
    let mut h = Sha256::new();
    for c in &classes {
        h.update(&class_bytes(c));
    }
    let o = Outcome {
        article: item.article(),
        name: item.name().into(),
        domain: (f.dom_lo, f.dom_hi),
        claim: item.claim(),
        method: "proof:affine",
        lo: r.lo,
        hi: r.hi,
        fail_below: r.fail_below,
        fail_above: r.fail_above,
        bad: None,
    };
    let shifts: Vec<String> = f.shifts.iter().map(|s| format!("{s}")).collect();
    let mut s = String::new();
    s += &format!("[function {}]\n", item.name());
    s += &format!(
        "article = {}\nwidth = {}\nperiod = {}\nm = {}\nz = {}\nshifts = {}\n",
        item.article(),
        f.w,
        f.p,
        f.m,
        f.z,
        if shifts.is_empty() { "-".into() } else { shifts.join(",") }
    );
    s += &format!("domain = {}\nx0 = {}\nclaim = {}\n", iv(f.dom_lo, f.dom_hi), f.x0, item.claim().map_or("-".into(), |(a, b)| iv(a, b)));
    s += &format!("proved = {}\nfail_below = {}\nfail_above = {}\n", iv(r.lo, r.hi), opt(r.fail_below), opt(r.fail_above));
    s += &format!("classes_sha256 = {}\nverdict = {}\n\n", hex(&h.finish()), o.verdict());
    (s, o)
}

/// The `[ordinal64 ...]` section for one parameter set.
pub fn ordinal_section(label: &str, k: &Ordinal64Params, era: &OrdEra, threads: usize, check: bool, errors: &mut Vec<String>) -> (String, Outcome) {
    let (lo, hi) = ord64::maximal_range(k, era, threads);
    let rep = ord64::check(k, era, lo, hi, threads);
    if check {
        for pc in rep.wrong.iter().take(3) {
            errors.push(format!("ordinal64 {label}: wrong piece {pc:?}"));
        }
        for (pc, q) in rep.black_box_failures.iter().take(3) {
            errors.push(format!("ordinal64 {label}: production differs at q={q} of {pc:?}"));
        }
        for d in [lo - 1, hi + 1] {
            let t = ordinal64_with(k, d as i64);
            if (t.year as i128, t.ordinal as u32, t.leap) == ordinal_ref(d) {
                errors.push(format!("ordinal64 {label}: {d} is correct, range not maximal"));
            }
        }
    }
    let (r1, e2) = ord64::residues(k);
    let show = |d: i128| {
        let t = ordinal64_with(k, d as i64);
        let (y, o, l) = ordinal_ref(d);
        format!("{d} gives ({}, {}, {}) calendar ({y}, {o}, {l})", t.year, t.ordinal, t.leap)
    };
    let mut s = String::new();
    s += &format!("[ordinal64 {label}]\n");
    s += &format!("eras = {}\ncen_mul = {}\njul_mul = {}\ncen_cut = {}\nr1 = {r1}\ne2 = {e2}\n", k.eras, k.cen_mul, k.jul_mul, k.cen_cut);
    s += &format!("d_shift = {}\ny_shift = {}\n", k.d_shift(), k.y_shift());
    s += &format!("proved = {}\ndays = {}\n", iv(lo, hi), hi - lo + 1);
    s += &format!("pieces = {}\npieces_sha256 = {}\nwrong_pieces = {}\n", rep.pieces, hex(&rep.sha256), rep.wrong.len());
    s += &format!("below_min = {}\nabove_max = {}\n\n", show(lo - 1), show(hi + 1));
    let o = Outcome {
        article: "fast-ordinal-date",
        name: format!("ordinal_benjoffe_fast64 with i64 input ({label}, eras {})", k.eras),
        domain: (i64::MIN as i128, i64::MAX as i128),
        claim: None,
        method: "proof:pieces",
        lo,
        hi,
        fail_below: Some(lo - 1),
        fail_above: Some(hi + 1),
        bad: None,
    };
    (s, o)
}

/// The whole certificate; with `check`, every class and piece end is validated
/// against the production functions and `errors` collects what failed.
pub fn generate(threads: usize, check: bool) -> (String, Vec<Outcome>, Vec<String>) {
    let mut errors = Vec::new();
    let mut s = String::new();
    s += "# fastdate series64 certificate (format 1). Regenerate: fastdate series-cert; check: fastdate check-series FILE\n";
    s += "# OP-09: the 64-bit range claims of Ben Joffe's date/time articles. PROOF.md sections 6-9.\n";
    s += "# [function]: residue classes x = period*t + s, v = c + d*t (mod 2^width), correct iff v in [a, b);\n";
    s += "#   classes_sha256 hashes the 104-byte class records (s, c, d, a, b, t_lo, t_hi) in s order.\n";
    s += "# [ordinal64]: pieces (p, q_lo..=q_hi) with constant (A, ijy, B, O); pieces_sha256 hashes the 45-byte records.\n";
    s += "format = 1\n\n";
    let mut outs = Vec::new();
    for item in items64() {
        let (t, o) = affine_section(&item, check, &mut errors);
        s += &t;
        outs.push(o);
    }
    let era = OrdEra::walk();
    for (label, k) in [("published", ORDINAL64_PUBLISHED), ("fastdate", ORDINAL64)] {
        let (t, o) = ordinal_section(label, &k, &era, threads, check, &mut errors);
        s += &t;
        outs.push(o);
    }
    (s, outs, errors)
}
