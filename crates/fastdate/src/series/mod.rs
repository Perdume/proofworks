//! Range claims of Ben Joffe's date/time article series, checked (OP-09).
//!
//! Every function from the articles' repositories that carries a range claim (and the
//! close relatives in the same files) gets an [`Outcome`]: the largest interval around
//! a base point on which it is correct, the first counterexamples on both sides, and
//! how that was established:
//!
//! * `proof:affine`: residue-class proof ([`affine`]), any width, no enumeration;
//! * `proof:pieces`: the piecewise proof of the 64-bit ordinal algorithm ([`ord64`]);
//! * `proof:steps`: nanosecond time-of-day, two evaluations per second (`PROOF.md` 10);
//! * `exhaustive`: every input of the domain.
//!
//! `fastdate series` prints one tab-separated line per outcome; the committed copy is
//! `proofs/series.tsv`. `PROOF.md` sections 6-10 explain the methods.

pub mod affine;
pub mod cert;
#[rustfmt::skip]
pub mod dow_table;
pub mod exhaust;
pub mod ord64;
pub mod transcribed;

use crate::dow::{DowFn, Form, dow_eval};
use crate::leap::{Fuzzy, Huffner, fuzzy_eval, huffner_eval};
use std::boxed::Box;
use std::format;
use std::string::String;
use std::vec::Vec;
use transcribed as tr;

/// One transcribed day-of-week function with its reference and claim.
#[derive(Clone, Copy, Debug)]
pub struct DowEntry {
    pub name: &'static str,
    pub f: DowFn,
    /// Width of the input type.
    pub bits: u8,
    /// Reference: `((rd + add) mod 7) + plus`.
    pub add: u8,
    pub plus: u8,
    /// Claimed input range.
    pub claim: (i128, i128),
}

impl DowEntry {
    pub fn domain(&self) -> (i128, i128) {
        let b = self.bits as u32;
        if self.f.signed { (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1) } else { (0, (1i128 << b) - 1) }
    }
    pub fn reference(&self, x: i128) -> u8 {
        ((x + self.add as i128).rem_euclid(7) + self.plus as i128) as u8
    }
    /// Bit pattern handed to [`dow_eval`].
    pub fn pattern(&self, x: i128) -> u64 {
        x as u64 // low 64 bits: two's complement for negative x
    }
    pub fn good(&self, x: i128) -> bool {
        dow_eval(&self.f, self.pattern(x)) == self.reference(x)
    }
}

/// Result for one function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub article: &'static str,
    pub name: String,
    pub domain: (i128, i128),
    pub claim: Option<(i128, i128)>,
    pub method: &'static str,
    pub lo: i128,
    pub hi: i128,
    pub fail_below: Option<i128>,
    pub fail_above: Option<i128>,
    /// Wrong inputs in the whole domain (exhaustive only).
    pub bad: Option<u64>,
}

impl Outcome {
    /// `exact`, `holds` (proved range strictly wider than claimed), `FAILS`, or
    /// `no claim`.
    pub fn verdict(&self) -> &'static str {
        match self.claim {
            None => "no claim",
            Some((a, b)) if a < self.lo || b > self.hi => "FAILS",
            Some((a, b)) if (a, b) == (self.lo, self.hi) => "exact",
            Some(_) => "holds, range is wider",
        }
    }
    pub const HEADER: &'static str = "article\tfunction\tdomain\tclaim\tmethod\tproved\tfirst_fail_below\tfirst_fail_above\twrong_in_domain\tverdict";
    pub fn line(&self) -> String {
        let iv = |(a, b): (i128, i128)| format!("{a}..={b}");
        let opt = |x: Option<i128>| x.map_or("-".into(), |v| format!("{v}"));
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.article,
            self.name,
            iv(self.domain),
            self.claim.map_or("-".into(), iv),
            self.method,
            if self.lo <= self.hi { iv((self.lo, self.hi)) } else { "empty".into() },
            opt(self.fail_below),
            opt(self.fail_above),
            self.bad.map_or("-".into(), |b| format!("{b}")),
            self.verdict()
        )
    }
}

/// How much to enumerate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Proofs, plus exhaustive scans of domains up to 2^20 values.
    Quick,
    /// Also every 32-bit exhaustive scan and the nanosecond step checks (minutes).
    Full,
}

fn from_scan(article: &'static str, name: String, domain: (i128, i128), claim: Option<(i128, i128)>, s: exhaust::Scan) -> Outcome {
    Outcome { article, name, domain, claim, method: "exhaustive", lo: s.lo, hi: s.hi, fail_below: s.fail_below, fail_above: s.fail_above, bad: Some(s.bad) }
}

// ---------------------------------------------------------------- day of week

/// The affine form of a day-of-week function (only `Form::Affine`).
pub fn dow_affine(e: &DowEntry) -> Option<affine::AffineForm> {
    if e.f.form != Form::Affine {
        return None;
    }
    let shifts: Vec<u32> = e.f.shifts.iter().filter(|&&s| s != 0).map(|&s| s as u32).collect();
    let p = 7u64 << shifts.iter().copied().max().unwrap_or(0);
    let (dom_lo, dom_hi) = e.domain();
    Some(affine::AffineForm { w: e.f.width as u32, p, m: e.f.m as u128, z: e.f.z as u128, shifts, dom_lo, dom_hi, x0: 0 })
}

/// `[a, b)` of correct values `v` for residue `s`.
pub fn dow_interval(e: &DowEntry, s: u64) -> (u128, u128) {
    let t = e.reference(s as i128) as u128;
    let unit = 1u128 << (e.f.width - 3);
    (t * unit, (t + 1) * unit)
}

pub fn dow_outcome_proof(e: &DowEntry) -> Option<(Outcome, Vec<affine::Class>)> {
    let form = dow_affine(e)?;
    let (r, classes) = affine::prove(&form, |s| dow_interval(e, s));
    let o = Outcome {
        article: "fast-day-of-week",
        name: e.name.into(),
        domain: e.domain(),
        claim: Some(e.claim),
        method: "proof:affine",
        lo: r.lo,
        hi: r.hi,
        fail_below: r.fail_below,
        fail_above: r.fail_above,
        bad: None,
    };
    Some((o, classes))
}

/// Wrong inputs of `a..=b`, with the reference kept incrementally and the shape
/// dispatched once per chunk.
fn dow_chunk(e: &DowEntry, a: i64, b: i64) -> (Option<i64>, Option<i64>, u64) {
    #[inline(always)]
    fn run(e: &DowEntry, a: i64, b: i64, eval: impl Fn(u64) -> u8) -> (Option<i64>, Option<i64>, u64) {
        let (mut first, mut last, mut cnt) = (None, None, 0u64);
        let mut r = (a + e.add as i64).rem_euclid(7) as u8;
        let mut x = a;
        loop {
            if eval(x as u64) != r + e.plus {
                if first.is_none() {
                    first = Some(x);
                }
                last = Some(x);
                cnt += 1;
            }
            if x == b {
                break;
            }
            x += 1;
            r = if r == 6 { 0 } else { r + 1 };
        }
        (first, last, cnt)
    }
    let f = e.f;
    match f.form {
        Form::Affine => run(e, a, b, |x| dow_eval(&DowFn { form: Form::Affine, ..f }, x)),
        Form::Hilo => run(e, a, b, |x| dow_eval(&DowFn { form: Form::Hilo, ..f }, x)),
        Form::Mulsub => run(e, a, b, |x| dow_eval(&DowFn { form: Form::Mulsub, ..f }, x)),
        Form::Muladd => run(e, a, b, |x| dow_eval(&DowFn { form: Form::Muladd, ..f }, x)),
    }
}

pub fn dow_outcome_exhaustive(e: &DowEntry, threads: usize) -> Outcome {
    let (lo, hi) = e.domain();
    // u64 domains are never scanned; i64 view of a <= 32-bit domain is exact
    let s = exhaust::scan_chunks(lo as i64, hi as i64, 0, threads, |a, b| dow_chunk(e, a, b));
    from_scan("fast-day-of-week", e.name.into(), (lo, hi), Some(e.claim), s)
}

pub fn dow_outcomes(mode: Mode, threads: usize) -> Vec<Outcome> {
    let mut out = Vec::new();
    for e in dow_table::DOW_TABLE.iter() {
        let n = e.domain().1 - e.domain().0 + 1;
        let proof = dow_outcome_proof(e).map(|(o, _)| o);
        let scan = if e.bits <= 32 && (mode == Mode::Full || n <= 1 << 20) { Some(dow_outcome_exhaustive(e, threads)) } else { None };
        match (proof, scan) {
            (Some(p), Some(s)) => {
                assert_eq!((p.lo, p.hi, p.fail_below, p.fail_above), (s.lo, s.hi, s.fail_below, s.fail_above), "{}: proof and scan disagree", e.name);
                out.push(Outcome { method: "proof:affine+exhaustive", bad: s.bad, ..p });
            }
            (Some(p), None) => out.push(p),
            (None, Some(s)) => out.push(s),
            (None, None) => {}
        }
    }
    out
}

// ---------------------------------------------------------------- leap year

#[derive(Clone, Copy, Debug)]
pub enum LeapFn {
    Fuzzy(Fuzzy),
    Huffner(Huffner),
}

/// A leap-year function from the article or `leap_tests.cpp`.
#[derive(Clone, Copy, Debug)]
pub struct LeapEntry {
    pub name: &'static str,
    pub f: LeapFn,
    pub signed: bool,
    pub bits: u8,
    pub claim: Option<(i128, i128)>,
}

pub fn textbook_leap(y: i128) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

impl LeapEntry {
    pub fn domain(&self) -> (i128, i128) {
        let b = self.bits as u32;
        if self.signed { (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1) } else { (0, (1i128 << b) - 1) }
    }
    pub fn eval(&self, y: i128) -> bool {
        let pat = y as u64;
        match self.f {
            LeapFn::Fuzzy(k) => fuzzy_eval(&k, pat),
            LeapFn::Huffner(k) => huffner_eval(&k, pat),
        }
    }
    pub fn good(&self, y: i128) -> bool {
        self.eval(y) == textbook_leap(y)
    }
}

pub const LEAP_TABLE: [LeapEntry; 8] = [
    LeapEntry {
        name: "isleap32_drepper_neri_schneider_v3_unrolled",
        f: LeapFn::Fuzzy(Fuzzy { width: 32, mul: (-1_030_792_151i32) as u32 as u64, bias: 0, add: 85_899_345, cut: 171_798_691 }),
        signed: true,
        bits: 32,
        claim: Some((-(1 << 31), (1 << 31) - 1)),
    },
    LeapEntry {
        name: "isleap32_benjoffe (fuzzy century)",
        f: LeapFn::Fuzzy(Fuzzy { width: 32, mul: 42_949_673, bias: 2_147_483_600, add: 0, cut: 171_798_692 }),
        signed: true,
        bits: 32,
        claim: Some((-(1 << 31), (1 << 31) - 1)),
    },
    LeapEntry {
        name: "u_isleap32_benjoffe",
        f: LeapFn::Fuzzy(Fuzzy { width: 32, mul: 42_949_673, bias: 0, add: 0, cut: 171_798_692 }),
        signed: false,
        bits: 32,
        claim: Some((0, (1 << 32) - 1)),
    },
    LeapEntry {
        name: "isleap16_benjoffe (sporule)",
        f: LeapFn::Fuzzy(Fuzzy { width: 16, mul: 23_593, bias: (1 << 15) / 100 * 100, add: 0, cut: 2622 }),
        signed: true,
        bits: 16,
        claim: None,
    },
    LeapEntry { name: "isleap64_benjoffe (sporule)", f: LeapFn::Fuzzy(crate::leap::FUZZY64), signed: true, bits: 64, claim: None },
    LeapEntry {
        name: "huffner_u32",
        f: LeapFn::Huffner(Huffner { width: 32, f: 1_073_750_999, mask: 3_221_352_463, t: 126_976, bias: 0 }),
        signed: false,
        bits: 32,
        claim: Some((0, 102_499)),
    },
    LeapEntry {
        name: "huffner_i16_bias32800",
        f: LeapFn::Huffner(Huffner { width: 32, f: 1_073_750_999, mask: 3_221_352_463, t: 126_976, bias: 32_800 }),
        signed: true,
        bits: 16,
        claim: Some((-32_768, 32_767)),
    },
    LeapEntry {
        name: "huffner_u64",
        f: LeapFn::Huffner(Huffner { width: 64, f: 4_611_686_019_114_582_671, mask: 13_835_058_121_854_156_815, t: 66_571_993_088, bias: 0 }),
        signed: false,
        bits: 64,
        claim: Some((0, 5_965_232_499)),
    },
];

/// Classes `y = 400t + r` need `v < cut` (`Some(true)`), `v >= cut` (`Some(false)`)
/// or nothing (`None`) for the fuzzy-century test to be right.
pub fn fuzzy_need(r: u64) -> Option<bool> {
    if !r.is_multiple_of(4) {
        None // never a leap year; `y & 3 != 0` and `y & 15 != 0`
    } else if !r.is_multiple_of(100) {
        if r.is_multiple_of(16) { None } else { Some(false) } // leap; the 16-test would miss it
    } else if !r.is_multiple_of(400) {
        Some(true) // century, not leap: only the 16-test says no
    } else {
        None // 400 | y: both tests say yes
    }
}

pub fn leap_affine(e: &LeapEntry) -> Option<affine::AffineForm> {
    let LeapFn::Fuzzy(k) = e.f else { return None };
    let w = k.width as u32;
    let m2 = 1u128 << w;
    let z = ((k.bias as u128 * k.mul as u128) + k.add as u128) % m2;
    let (dom_lo, dom_hi) = e.domain();
    Some(affine::AffineForm { w, p: 400, m: k.mul as u128 % m2, z, shifts: Vec::new(), dom_lo, dom_hi, x0: 0 })
}

pub fn leap_interval(e: &LeapEntry, s: u64) -> (u128, u128) {
    let LeapFn::Fuzzy(k) = e.f else { unreachable!() };
    let m2 = 1u128 << k.width;
    match fuzzy_need(s) {
        None => (0, m2),
        Some(true) => (0, k.cut as u128),
        Some(false) => (k.cut as u128, m2),
    }
}

pub fn leap_outcome_proof(e: &LeapEntry) -> Option<(Outcome, Vec<affine::Class>)> {
    let form = leap_affine(e)?;
    let (r, classes) = affine::prove(&form, |s| leap_interval(e, s));
    Some((
        Outcome {
            article: "fast-leap-year",
            name: e.name.into(),
            domain: e.domain(),
            claim: e.claim,
            method: "proof:affine",
            lo: r.lo,
            hi: r.hi,
            fail_below: r.fail_below,
            fail_above: r.fail_above,
            bad: None,
        },
        classes,
    ))
}

pub fn leap_outcomes(mode: Mode, threads: usize) -> Vec<Outcome> {
    let mut out = Vec::new();
    for e in LEAP_TABLE.iter() {
        let (lo, hi) = e.domain();
        let proof = leap_outcome_proof(e).map(|(o, _)| o);
        let small = hi - lo < 1 << 20;
        let scan = if e.bits <= 32 && (mode == Mode::Full || small) {
            Some(from_scan("fast-leap-year", e.name.into(), (lo, hi), e.claim, exhaust::scan(lo as i64, hi as i64, 0, threads, |y| e.good(y as i128))))
        } else {
            None
        };
        match (proof, scan) {
            (Some(p), Some(s)) => {
                assert_eq!((p.lo, p.hi, p.fail_below, p.fail_above), (s.lo, s.hi, s.fail_below, s.fail_above), "{}: proof and scan disagree", e.name);
                out.push(Outcome { method: "proof:affine+exhaustive", bad: s.bad, ..p });
            }
            (Some(p), None) => out.push(p),
            (None, Some(s)) => out.push(s),
            (None, None) => {
                // 64-bit Hüffner: scan the claimed range and a little beyond.
                if mode == Mode::Full {
                    let (_, ch) = e.claim.unwrap();
                    let top = (ch + (1 << 24)) as i64;
                    let s = exhaust::scan(0, top, 0, threads, |y| e.good(y as i128));
                    let mut o = from_scan("fast-leap-year", e.name.into(), (lo, hi), e.claim, s);
                    o.method = "exhaustive (0..=claim+2^24)";
                    o.bad = None;
                    out.push(o);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- time of day

pub type TodFn = fn(u32) -> tr::Hms;

/// A time-of-day table row: name, function, sub-units per second, claim, leap-second variant.
pub type TodRow = (&'static str, TodFn, u64, Option<(i128, i128)>, bool);

/// (name, function, sub-units per second, claim from the article, leap-second variant)
pub const TOD_TABLE: [TodRow; 22] = [
    ("time_benjoffe_v1", tr::time_benjoffe_v1, 1, Some((0, u32::MAX as i128)), false),
    ("time_benjoffe_v1_fp", tr::time_benjoffe_v1_fp, 1, Some((0, 2_257_198)), false),
    ("time_benjoffe_v2", tr::time_benjoffe_v2, 1, Some((0, 2_255_818)), false),
    ("time_benjoffe_v2_64", tr::time_benjoffe_v2_64, 1, Some((0, 2_255_818)), false),
    ("time_benjoffe_v3", tr::time_benjoffe_v3, 1, Some((0, 2_257_198)), false),
    ("time_benjoffe_v3b", tr::time_benjoffe_v3b, 1, None, false),
    ("time_benjoffe_v3c", tr::time_benjoffe_v3c, 1, None, false),
    ("time_benjoffe_v3_64", tr::time_benjoffe_v3_64, 1, Some((0, 2_257_198)), false),
    ("time_benjoffe_v3_64b", tr::time_benjoffe_v3_64b, 1, None, false),
    ("time_benjoffe_v4", tr::time_benjoffe_v4, 1, Some((0, 115_199)), false),
    ("time_benjoffe_leap0", tr::time_benjoffe_leap0, 1, Some((0, 86_400)), true),
    ("time_benjoffe_leap1", tr::time_benjoffe_leap1, 1, Some((0, 86_400)), true),
    ("time_benjoffe_leap2", tr::time_benjoffe_leap2, 1, None, true),
    ("time_benjoffe_ds1", tr::time_benjoffe_ds1, 10, None, false),
    ("time_benjoffe_cs1", tr::time_benjoffe_cs1, 100, None, false),
    ("time_benjoffe_cs2", tr::time_benjoffe_cs2, 100, None, false),
    ("time_benjoffe_ms1", tr::time_benjoffe_ms1, 1000, None, false),
    ("time_benjoffe_ms2", tr::time_benjoffe_ms2, 1000, Some((0, u32::MAX as i128)), false),
    ("time_consroe_1", tr::time_consroe_1, 1, Some((0, 1_198_378)), false),
    ("time_consroe_2", tr::time_consroe_2, 1, Some((0, 41_288_398)), false),
    ("time_neri", tr::time_neri, 1, Some((0, 97_612_918)), false),
    ("time_neri_fp", tr::time_neri_fp, 1, None, false),
];

pub type NsFn = fn(u64) -> tr::Hms;
pub type NsQuotFn = fn(u64) -> tr::NsQuot;

/// Nanosecond functions and their quotients ([`tr::NsQuot`]).
pub const NS_TABLE: [(&str, NsFn, NsQuotFn); 6] = [
    ("time_benjoffe_ns1", tr::time_benjoffe_ns1, tr::quot_ns1),
    ("time_benjoffe_ns2", tr::time_benjoffe_ns2, tr::quot_ns2),
    ("time_benjoffe_ns3", tr::time_benjoffe_ns3, tr::quot_ns3),
    ("time_benjoffe_ns4", tr::time_benjoffe_ns4, tr::quot_ns4),
    ("time_benjoffe_ns5", tr::time_benjoffe_ns5, tr::quot_ns5),
    ("time_benjoffe_ns6", tr::time_benjoffe_ns6, tr::quot_ns6),
];

pub fn tod_outcomes(mode: Mode, threads: usize) -> Vec<Outcome> {
    let mut out = Vec::new();
    for (name, f, scale, claim, leap) in TOD_TABLE {
        if mode == Mode::Quick && !leap {
            continue;
        }
        let hi = if leap { 86_401i64 } else { u32::MAX as i64 };
        let s = exhaust::scan(0, hi, 0, threads, |t| {
            let want = if leap { tr::time_ref_leap(t as u64) } else { tr::time_ref(t as u64, scale) };
            f(t as u32) == want
        });
        out.push(from_scan("fast-time-of-day", name.into(), (0, hi as i128), claim, s));
    }
    if mode == Mode::Full {
        for (name, f, q) in NS_TABLE {
            out.push(ns_steps(name, f, q, threads));
        }
    }
    out
}

const NS: u64 = 1_000_000_000;

/// Nanosecond functions (`PROOF.md` section 10). On second `k`, `[k*1e9, (k+1)*1e9)`,
/// the reference is `(h(k), m(k), s(k), t - k*1e9)`. Every quotient the function
/// computes from `t` (`time`, `tmin`, `hour`, see [`tr::NsQuot`]) is non-decreasing in
/// `t`. So if at both ends of the second the quotients equal `(k, k/60, k/3600)` and
/// nothing wraps at the upper end, they are constant on the whole second, the output
/// depends on `t` only through `t - C mod 2^32` for a constant `C`, and it is right on
/// the whole second iff it is right at one end. The first second whose ends fail this
/// is then scanned exhaustively for the first wrong `t`.
pub fn ns_steps(name: &'static str, f: NsFn, quot: NsQuotFn, threads: usize) -> Outcome {
    let good = |t: u64| f(t) == tr::time_ref(t, NS);
    let end_ok = |t: u64| {
        let k = (t / NS) as u128;
        let q = quot(t);
        good(t) && q.time == k && q.tmin.is_none_or(|m| m == k / 60) && q.hour.is_none_or(|h| h == k / 3600) && !q.wraps
    };
    // second k is [k*1e9, min((k+1)*1e9 - 1, u64::MAX)]; the last one is partial
    let last_k = u64::MAX / NS;
    let end = |k: u64| if k == last_k { u64::MAX } else { k * NS + NS - 1 };
    // find the first bad second with `threads` workers over blocks of seconds
    let block = 1u64 << 22;
    let mut k0 = 0u64;
    let first_bad_k = loop {
        if k0 > last_k {
            break None;
        }
        let span = block * threads as u64;
        let hits: Vec<Option<u64>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads as u64)
                .map(|i| {
                    let end_ok = &end_ok;
                    sc.spawn(move || {
                        let a = k0 + i * block;
                        let b = (a + block).min(last_k + 1);
                        (a..b).find(|&k| !end_ok(k * NS) || !end_ok(end(k)))
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        if let Some(k) = hits.into_iter().flatten().min() {
            break Some(k);
        }
        k0 += span;
    };
    let (hi, fail_above) = match first_bad_k {
        None => (u64::MAX as i128, None),
        Some(k) => {
            let s = exhaust::scan((k * NS) as i64, end(k) as i64, (k * NS) as i64, threads, |t| good(t as u64));
            let first = s.fail_above.expect("a wrong end implies a wrong value");
            (first - 1, Some(first))
        }
    };
    Outcome {
        article: "fast-time-of-day",
        name: name.into(),
        domain: (0, u64::MAX as i128),
        claim: None,
        method: "proof:steps",
        lo: 0,
        hi,
        fail_below: None,
        fail_above,
        bad: None,
    }
}

// ---------------------------------------------------------------- safe date, ordinal 32

/// Proleptic Gregorian (year, month, day) of a day count, by Hinnant's algorithm in i128
/// (independent of the algorithms under test; checked against the walked era in tests).
pub fn civil_ref(days: i128) -> (i128, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i128, m, d)
}

/// [`civil_ref`] in `i64` (exact for |days| < 2^60), for the 2^32-input scans.
pub fn civil_ref64(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// [`ordinal_ref`] in `i64`.
pub fn ordinal_ref64(days: i64) -> (i64, u32, bool) {
    let (y, m, d) = civil_ref64(days);
    const CUM: [u32; 13] = [0, 0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    (y, CUM[m as usize] + d + (leap && m > 2) as u32, leap)
}

/// (year, ordinal, leap) of a day count.
pub fn ordinal_ref(days: i128) -> (i128, u32, bool) {
    let (y, _, _) = civil_ref(days);
    let jan1 = days_from_civil_ref(y, 1, 1);
    (y, (days - jan1 + 1) as u32, textbook_leap(y))
}

pub fn days_from_civil_ref(y: i128, m: u32, d: u32) -> i128 {
    let y = y - (m <= 2) as i128;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i128;
    let doy = (153 * mp + 2) / 5 + d as i128 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

const I32: (i128, i128) = (i32::MIN as i128, i32::MAX as i128);

pub fn safe_outcomes(mode: Mode, threads: usize) -> Vec<Outcome> {
    let mut out = Vec::new();
    if mode == Mode::Quick {
        return out;
    }
    type ToDate = fn(i32) -> (i32, u32, u32);
    let to_date_rows: [(&str, ToDate); 4] = [
        ("benjoffe_article_2::to_date", tr::article2_to_date),
        ("benjoffe_article_2_l1::to_date", tr::article2_l1_to_date),
        ("benjoffe_fast32_v1_wide::to_date (x86)", |d| tr::fast32_v1_wide_to_date(d, false)),
        ("benjoffe_fast32_v1_wide::to_date (ARM)", |d| tr::fast32_v1_wide_to_date(d, true)),
    ];
    for (name, f) in to_date_rows {
        let s = exhaust::scan(i32::MIN as i64, i32::MAX as i64, 0, threads, |d| {
            let (y, m, dd) = f(d as i32);
            (y as i64, m, dd) == civil_ref64(d)
        });
        out.push(from_scan("safe-date", name.into(), I32, Some(I32), s));
    }
    // inverse: every date whose day count is an i32
    let s = exhaust::scan(i32::MIN as i64, i32::MAX as i64, 0, threads, |d| {
        let (y, m, dd) = civil_ref64(d);
        tr::article2_to_rata_die(y as i32, m, dd) as i64 == d
    });
    out.push(from_scan("safe-date", "benjoffe_article_2::to_rata_die (dates of every i32 day)".into(), I32, Some(I32), s));
    out
}

pub fn ordinal32_outcomes(mode: Mode, threads: usize) -> Vec<Outcome> {
    let mut out = Vec::new();
    if mode == Mode::Full {
        let s = exhaust::scan(i32::MIN as i64, i32::MAX as i64, 0, threads, |d| {
            let (y, o, l) = crate::ordinal::ordinal32(d as i32);
            (y as i64, o, l) == ordinal_ref64(d)
        });
        out.push(from_scan("fast-ordinal-date", "ordinal_benjoffe_fast32".into(), I32, Some((-869_850_215, 869_848_022)), s));
        let s = exhaust::scan(i32::MIN as i64, i32::MAX as i64, 0, threads, |d| {
            let t = crate::ordinal::ordinal64_with(&crate::ordinal::ORDINAL64_PUBLISHED, d);
            (t.year as i32 as i64, t.ordinal as u32, t.leap) == ordinal_ref64(d)
        });
        out.push(from_scan("fast-ordinal-date", "ordinal_benjoffe_fast64 (int32_t input, as published)".into(), I32, None, s));
    }
    // month/day from ordinal: all 731 inputs, both scales, repository and article text
    type Md = fn(u32, bool, u32) -> (u8, u8);
    let rows: [(u32, &str, Md); 4] = [
        (1, "month_day_from_ordinal (repository, SCALE=1 ARM)", crate::ordinal::month_day_scaled),
        (2, "month_day_from_ordinal (repository, SCALE=2 x86)", crate::ordinal::month_day_scaled),
        (1, "month_day_from_ordinal (article text `<`, SCALE=1)", crate::ordinal::month_day_article),
        (2, "month_day_from_ordinal (article text `<`, SCALE=2)", crate::ordinal::month_day_article),
    ];
    for (scale, name, f) in rows {
        let mut bad = 0u64;
        for leap in [false, true] {
            let y = if leap { 2000 } else { 2001 };
            let jan1 = days_from_civil_ref(y, 1, 1);
            for o in 1..=(365 + leap as u32) {
                let (_, m, d) = civil_ref(jan1 + o as i128 - 1);
                let (gm, gd) = f(o, leap, scale);
                bad += ((gm as u32, gd as u32) != (m, d)) as u64;
            }
        }
        out.push(Outcome {
            article: "fast-ordinal-date",
            name: name.into(),
            domain: (1, 731),
            claim: Some((1, 731)),
            method: "exhaustive (365 + 366 days)",
            lo: if bad == 0 { 1 } else { 0 },
            hi: if bad == 0 { 731 } else { -1 },
            fail_below: None,
            fail_above: None,
            bad: Some(bad),
        });
    }
    out
}

/// Correctness of one input for a committed row that quick mode does not recompute.
fn row_good(article: &str, name: &str) -> Option<Box<dyn Fn(i128) -> bool>> {
    if let Some(e) = dow_table::DOW_TABLE.iter().find(|e| e.name == name) {
        return Some(Box::new(move |x| e.good(x)));
    }
    if let Some(e) = LEAP_TABLE.iter().find(|e| e.name == name) {
        return Some(Box::new(move |x| e.good(x)));
    }
    if let Some(&(_, f, scale, _, leap)) = TOD_TABLE.iter().find(|r| r.0 == name) {
        return Some(Box::new(move |t| f(t as u32) == if leap { tr::time_ref_leap(t as u64) } else { tr::time_ref(t as u64, scale) }));
    }
    if let Some(&(_, f, _)) = NS_TABLE.iter().find(|r| r.0 == name) {
        return Some(Box::new(move |t| f(t as u64) == tr::time_ref(t as u64, NS)));
    }
    let date = |f: fn(i32) -> (i32, u32, u32)| -> Box<dyn Fn(i128) -> bool> {
        Box::new(move |d| {
            let (y, m, dd) = f(d as i32);
            (y as i64, m, dd) == civil_ref64(d as i64)
        })
    };
    match (article, name) {
        ("safe-date", "benjoffe_article_2::to_date") => Some(date(tr::article2_to_date)),
        ("safe-date", "benjoffe_article_2_l1::to_date") => Some(date(tr::article2_l1_to_date)),
        ("safe-date", "benjoffe_fast32_v1_wide::to_date (x86)") => Some(date(|d| tr::fast32_v1_wide_to_date(d, false))),
        ("safe-date", "benjoffe_fast32_v1_wide::to_date (ARM)") => Some(date(|d| tr::fast32_v1_wide_to_date(d, true))),
        ("safe-date", "benjoffe_article_2::to_rata_die (dates of every i32 day)") => Some(Box::new(|d| {
            let (y, m, dd) = civil_ref64(d as i64);
            tr::article2_to_rata_die(y as i32, m, dd) as i128 == d
        })),
        ("fast-ordinal-date", "ordinal_benjoffe_fast32") => Some(Box::new(|d| {
            let (y, o, l) = crate::ordinal::ordinal32(d as i32);
            (y as i64, o, l) == ordinal_ref64(d as i64)
        })),
        ("fast-ordinal-date", "ordinal_benjoffe_fast64 (int32_t input, as published)") => Some(Box::new(|d| {
            let t = crate::ordinal::ordinal64_with(&crate::ordinal::ORDINAL64_PUBLISHED, d as i64);
            (t.year as i32 as i64, t.ordinal as u32, t.leap) == ordinal_ref64(d as i64)
        })),
        _ => None,
    }
}

/// Spot check of a committed row (`proved` is `lo..=hi`, `fail_above` a number or
/// `-`): the recorded first counterexample above is wrong, and the first and last
/// 2^16 inputs of the range plus 2^16 inputs spread over it are right. Returns the
/// number of evaluations.
pub fn spot_check(article: &str, name: &str, proved: &str, fail_above: &str) -> Result<u64, String> {
    let good = row_good(article, name).ok_or("no function for this row")?;
    let (lo, hi) = proved.split_once("..=").ok_or("bad range")?;
    let (lo, hi): (i128, i128) = (lo.parse().map_err(|_| "bad lo")?, hi.parse().map_err(|_| "bad hi")?);
    let mut n = 0u64;
    if fail_above != "-" {
        let x: i128 = fail_above.parse().map_err(|_| "bad fail_above")?;
        n += 1;
        if good(x) {
            return Err(format!("recorded counterexample {x} is right"));
        }
    }
    let k = 1i128 << 16;
    let span = hi - lo + 1;
    let xs = (lo..lo + k.min(span)).chain((hi - k.min(span) + 1)..=hi).chain((0..k).map(|i| lo + span * i / k));
    for x in xs {
        n += 1;
        if !good(x) {
            return Err(format!("{x} is inside the recorded range but wrong"));
        }
    }
    Ok(n)
}

/// Every outcome in a fixed order.
pub fn all(mode: Mode, threads: usize) -> Vec<Outcome> {
    all_of(mode, threads, None)
}

/// [`all`], restricted to one article (`fast-day-of-week`, `fast-leap-year`,
/// `fast-time-of-day`, `safe-date`, `fast-ordinal-date`).
pub fn all_of(mode: Mode, threads: usize, only: Option<&str>) -> Vec<Outcome> {
    let want = |a: &str| only.is_none_or(|o| o == a);
    let mut v = Vec::new();
    if want("fast-day-of-week") {
        v.extend(dow_outcomes(mode, threads));
    }
    if want("fast-leap-year") {
        v.extend(leap_outcomes(mode, threads));
    }
    if want("fast-time-of-day") {
        v.extend(tod_outcomes(mode, threads));
    }
    if want("safe-date") {
        v.extend(safe_outcomes(mode, threads));
    }
    if want("fast-ordinal-date") {
        v.extend(ordinal32_outcomes(mode, threads));
        let era = ord64::OrdEra::walk();
        let mut errors = Vec::new();
        for (label, k) in [("published", crate::ordinal::ORDINAL64_PUBLISHED), ("fastdate", crate::ordinal::ORDINAL64)] {
            v.push(cert::ordinal_section(label, &k, &era, threads, false, &mut errors).1);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_ref_matches_walked_era() {
        let era = crate::proof::Era::walk();
        for d in (-1_000_000i128..1_000_000).step_by(997).chain([-719_468, 0, 11_016]) {
            let (y, m, dd) = era.civil(d);
            assert_eq!(civil_ref(d), (y, m as u32, dd as u32));
            assert_eq!(days_from_civil_ref(y, m as u32, dd as u32), d);
            assert_eq!(civil_ref64(d as i64), (y as i64, m as u32, dd as u32));
            assert_eq!(ordinal_ref64(d as i64), {
                let (a, b, c) = ordinal_ref(d);
                (a as i64, b, c)
            });
        }
    }

    #[test]
    fn dow_table_has_280_functions() {
        assert_eq!(dow_table::DOW_TABLE.len(), 280);
        assert_eq!(dow_table::DOW_TABLE.iter().filter(|e| e.bits == 64).count(), 56);
    }
}
