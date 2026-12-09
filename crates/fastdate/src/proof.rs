//! Full-range proof of [`civil_from_days`](crate::civil::civil_from_days) and
//! [`days_from_civil`](crate::civil::days_from_civil).
//!
//! The argument is in `PROOF.md`. In short: write `rev = 146097*q + p` with
//! `0 <= p < 146097`. For fixed `p` the three values
//! `A = cen - 4q`, `B = hi - 400q` and `C = ypt` are monotone step functions of `q`
//! (A non-increasing; B non-decreasing while A is fixed; C non-decreasing while A and
//! B are fixed), and once (A, B, C) is fixed the output month and day are fixed and
//! the output year moves by exactly -400 per step of `q`, which is also what the
//! calendar does. So the domain splits into "pieces" `(p, q_lo..=q_hi)` on which
//! (A, B, C) is constant, and one comparison with the calendar per piece covers
//! every day in it.
//!
//! Two independent piece enumerations exist and must produce byte-identical piece
//! lists (same SHA-256):
//! * [`closed_form_pieces`] derives the breakpoints from the algebra (the prover);
//! * [`black_box_pieces`] only evaluates the production function and finds each
//!   piece end by galloping + binary search, which is valid because the set of `q`
//!   with the same (A, B, C) as `q_lo` is an interval starting at `q_lo` (the
//!   checker). It checks both ends of every piece against a calendar built by
//!   walking day by day.
//!
//! `research/fastdate/check_cert.py` is a third, Python big-integer implementation.

use crate::civil::{EPOCH_FROM_MARCH0, JOFFE64, Joffe64Params, MAX_DAYS, MIN_DAYS, Trace, joffe64_with};
use crate::sha256::Sha256;
use std::string::String;
use std::vec::Vec;

/// Days in a 400-year Gregorian era.
pub const PERIOD: u64 = 146_097;

/// Reference calendar for one era, built by walking day by day from 0000-03-01.
/// Deliberately shares no code with the algorithms under test.
pub struct Era {
    /// (years since 0000, month, day) for day `w` after 0000-03-01, `w < 146097`.
    ymd: Vec<(u16, u8, u8)>,
}

impl core::fmt::Debug for Era {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Era({} days)", self.ymd.len())
    }
}

impl Default for Era {
    fn default() -> Self {
        Self::walk()
    }
}

impl Era {
    pub fn walk() -> Era {
        fn leap(y: i64) -> bool {
            y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
        }
        let len = |y: i64, m: u8| -> u8 {
            match m {
                4 | 6 | 9 | 11 => 30,
                2 if leap(y) => 29,
                2 => 28,
                _ => 31,
            }
        };
        let mut ymd = Vec::with_capacity(PERIOD as usize);
        let (mut y, mut m, mut d) = (0i64, 3u8, 1u8);
        while ymd.len() < PERIOD as usize {
            ymd.push((y as u16, m, d));
            d += 1;
            if d > len(y, m) {
                d = 1;
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
        }
        assert_eq!((y, m, d), (400, 3, 1), "one era is 146097 days");
        Era { ymd }
    }

    /// Proleptic Gregorian date of any day count (i128, so it never overflows).
    pub fn civil(&self, days: i128) -> (i128, u8, u8) {
        let z = days + EPOCH_FROM_MARCH0 as i128;
        let k = z.div_euclid(PERIOD as i128);
        let (y, m, d) = self.ymd[z.rem_euclid(PERIOD as i128) as usize];
        (400 * k + y as i128, m, d)
    }

    /// Date of day `w` (0..146097) after 0000-03-01.
    pub fn at(&self, w: usize) -> (u16, u8, u8) {
        self.ymd[w]
    }
}

/// A maximal run `q_lo..=q_hi` (for one `p`) on which (A, B, C) is constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub p: u32,
    pub q_lo: u64,
    pub q_hi: u64,
    /// A = cen - 4q (can be -1)
    pub a: i64,
    /// B = hi - 400q
    pub b: u64,
    /// C = ypt
    pub c: u64,
}

impl Piece {
    /// Canonical 44-byte little-endian record hashed into the certificate:
    /// `p:u32, q_lo:u64, q_hi:u64, A:i64, B:u64, C:u64`.
    pub fn bytes(&self) -> [u8; 44] {
        let mut o = [0u8; 44];
        o[0..4].copy_from_slice(&self.p.to_le_bytes());
        o[4..12].copy_from_slice(&self.q_lo.to_le_bytes());
        o[12..20].copy_from_slice(&self.q_hi.to_le_bytes());
        o[20..28].copy_from_slice(&self.a.to_le_bytes());
        o[28..36].copy_from_slice(&self.b.to_le_bytes());
        o[36..44].copy_from_slice(&self.c.to_le_bytes());
        o
    }
}

/// The checked domain in `rev` coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Domain {
    pub k: Joffe64Params,
    /// `rev` runs over `0..=rev_max`; `days = d_shift - rev`.
    pub rev_max: u64,
}

impl Domain {
    /// The published range of the production constants.
    pub fn joffe64() -> Domain {
        Domain { k: JOFFE64, rev_max: JOFFE64.d_shift() - MIN_DAYS as u64 }
    }
    pub fn q_max(&self, p: u64) -> Option<u64> {
        if p > self.rev_max { None } else { Some((self.rev_max - p) / PERIOD) }
    }
    /// r1 = 2^66 - 146097*c1 and e2 = 1461*c2 - 2^66 (as i128).
    pub fn residues(&self) -> (i128, i128) {
        let two66 = 1i128 << 66;
        (two66 - PERIOD as i128 * self.k.c1 as i128, 1461 * self.k.c2 as i128 - two66)
    }
    /// Side conditions of the lemma: r1 >= 0, e2 >= 0, and neither `rev`, `jul` nor
    /// the output year wraps anywhere in the domain (`jul` and the year are monotone
    /// in `rev`, so the end points decide).
    pub fn side_conditions(&self) -> Result<(), String> {
        let (r1, e2) = self.residues();
        if r1 < 0 || e2 < 0 {
            return Err(std::format!("lemma needs r1 >= 0 and e2 >= 0, got r1={r1} e2={e2}"));
        }
        let d_shift = self.k.d_shift() as i128;
        if d_shift - (self.rev_max as i128) < i64::MIN as i128 || d_shift > i64::MAX as i128 {
            return Err("days of the domain do not fit i64".into());
        }
        let rev = self.rev_max as u128;
        let cen = (rev * self.k.c1 as u128) >> 64;
        let jul = rev + cen - cen / 4;
        if jul >= 1u128 << 64 {
            return Err("jul wraps".into());
        }
        let (r1, e2) = (r1 as u128, e2 as u128);
        let q = self.rev_max as u128 / PERIOD as u128 + 1;
        if q * r1 >= 1u128 << 64 || q * 100 * e2 >= 1u128 << 64 {
            return Err("error terms exceed 2^64 (A or B could jump by more than one)".into());
        }
        Ok(())
    }
}

/// (A, B, C) and the trace at `rev = 146097*q + p`.
#[inline(always)]
fn invariants(dom: &Domain, p: u64, q: u64) -> (i64, u64, u64, Trace) {
    let rev = PERIOD * q + p;
    let t = joffe64_with(&dom.k, dom.k.d_shift().wrapping_sub(rev) as i64);
    debug_assert_eq!(t.rev, rev);
    ((t.cen as i128 - 4 * q as i128) as i64, t.hi.wrapping_sub(400 * q), t.ypt, t)
}

/// Problems found while checking pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub days: i64,
    pub got: (i64, u8, u8),
    pub want: (i128, u8, u8),
}

/// Checks one point against the walked calendar.
fn check_point(dom: &Domain, era: &Era, rev: u64, t: &Trace) -> Option<Mismatch> {
    let days = dom.k.d_shift().wrapping_sub(rev) as i64;
    let want = era.civil(days as i128);
    let got = (t.year, t.month, t.day);
    if (got.0 as i128, got.1, got.2) == want { None } else { Some(Mismatch { days, got, want }) }
}

/// Result of enumerating the pieces of a range of `p`.
#[derive(Default, Debug)]
pub struct Chunk {
    pub bytes: Vec<u8>,
    pub pieces: u64,
    pub evals: u64,
    pub mismatches: Vec<Mismatch>,
    /// days_from_civil(civil_from_days(d)) != d at a piece end point
    pub inverse_failures: Vec<i64>,
}

/// The checker: finds every piece by evaluating the production function only.
pub fn black_box_pieces(dom: &Domain, era: &Era, ps: core::ops::Range<u64>) -> Chunk {
    let mut out = Chunk::default();
    for p in ps {
        let Some(q_max) = dom.q_max(p) else { continue };
        let mut q = 0u64;
        while q <= q_max {
            let (a, b, c, t0) = invariants(dom, p, q);
            out.evals += 1;
            let same = |x: u64, n: &mut u64| {
                *n += 1;
                let (a2, b2, c2, _) = invariants(dom, p, x);
                (a2, b2, c2) == (a, b, c)
            };
            // gallop: `lo` is known to be in the run, `hi` is known not to be (or past q_max)
            let (mut lo, mut step) = (q, 1u64);
            let mut hi = loop {
                let nx = lo + step;
                if nx > q_max {
                    break q_max + 1;
                }
                if same(nx, &mut out.evals) {
                    lo = nx;
                    step *= 2;
                } else {
                    break nx;
                }
            };
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if same(mid, &mut out.evals) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let t1 = invariants(dom, p, lo).3;
            let ends: &[&Trace] = if lo == q { &[&t0] } else { &[&t0, &t1] };
            // one mismatch record per failing piece (as the closed form reports)
            if let Some(m) = ends.iter().find_map(|t| check_point(dom, era, t.rev, t)) {
                out.mismatches.push(m);
            }
            for t in ends.iter().copied() {
                if dom.k == JOFFE64 {
                    let days = JOFFE64.d_shift().wrapping_sub(t.rev) as i64;
                    if crate::civil::days_from_civil(t.year, t.month, t.day) != days {
                        out.inverse_failures.push(days);
                    }
                }
            }
            let piece = Piece { p: p as u32, q_lo: q, q_hi: lo, a, b, c };
            out.bytes.extend_from_slice(&piece.bytes());
            out.pieces += 1;
            q = lo + 1;
        }
    }
    out
}

fn ceil_div(a: i128, b: i128) -> i128 {
    -((-a).div_euclid(b))
}

/// The prover: derives every breakpoint from the algebra of PROOF.md section 2, and
/// checks the closed-form output of each piece against the calendar. Does not call
/// the production function.
pub fn closed_form_pieces(dom: &Domain, era: &Era, ps: core::ops::Range<u64>) -> Chunk {
    let k = &dom.k;
    let two64: i128 = 1 << 64;
    let (r1, e2) = dom.residues();
    let s = 100 * e2;
    let mut out = Chunk::default();
    for p in ps {
        let Some(q_max) = dom.q_max(p) else { continue };
        let q_max = q_max as i128;
        let pc = p as u128 * k.c1 as u128;
        let (c0, f) = ((pc >> 64) as i128, (pc as u64) as i128);
        let w = (PERIOD - 1 - p) as usize;
        let (yw, mw, dw) = era.at(w);
        let mut q: i128 = 0;
        while q <= q_max {
            // A: 0 while q*r1 <= f, then -1 (r1 > 0); see the side conditions
            let (e1, q_end_a) = if q * r1 <= f { (0, if r1 == 0 { q_max } else { (f / r1).min(q_max) }) } else { (-1, q_max) };
            let a = c0 + e1;
            let j = p as i128 + a - a.div_euclid(4);
            let jc = j as u128 * k.c2 as u128;
            let (h, l) = ((jc >> 64) as i128, (jc as u64) as i128);
            // B = H + carry, carry = [L + s*q >= 2^64]
            let q_carry = if s == 0 { i128::MAX } else { ceil_div(two64 - l, s) };
            let (carry, q_end_b) = if q < q_carry { (0, q_end_a.min(q_carry - 1)) } else { (1, q_end_a) };
            let lp = l - carry * two64;
            let ym = k.ypt_mul as i128;
            while q <= q_end_b {
                let low = lp + s * q;
                let ypt = (ym * low) >> 64;
                let q_end_c = if s == 0 { q_end_b } else { (ceil_div((ypt + 1) * two64 - ym * lp, ym * s) - 1).min(q_end_b) };
                // closed-form output of the piece
                let b = h + carry;
                let yrs_mod4 = (k.y_shift() as i128 - b).rem_euclid(4);
                let bump = (ypt < k.bump_lim as i128) as i128;
                let shift = if bump == 1 { k.shift_lo } else { k.shift_hi } as i128;
                let n = yrs_mod4 * 512 + shift - ypt;
                let month = (n >> 16) as u8;
                let day = (((n & 0xffff) as u128 * k.c3 as u128) >> 64) as u8 + 1;
                // year(q) = y_shift - B + bump - 400q; calendar: 400(eras - q - 1) + Y[w]
                let year_ok = k.y_shift() as i128 - b + bump == 400 * (k.eras as i128 - 1) + yw as i128;
                out.evals += 1;
                if n < 0 || !(year_ok && month == mw && day == dw) {
                    let rev = PERIOD as i128 * q + p as i128;
                    let days = (k.d_shift() as i128 - rev) as i64;
                    let y = k.y_shift() as i128 - b + bump - 400 * q;
                    out.mismatches.push(Mismatch { days, got: (y as i64, month, day), want: era.civil(days as i128) });
                }
                let piece = Piece { p: p as u32, q_lo: q as u64, q_hi: q_end_c as u64, a: a as i64, b: b as u64, c: ypt as u64 };
                out.bytes.extend_from_slice(&piece.bytes());
                out.pieces += 1;
                q = q_end_c + 1;
            }
        }
    }
    out
}

/// Which enumeration to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    BlackBox,
    ClosedForm,
}

/// Summary of a whole-domain run.
#[derive(Debug)]
pub struct Report {
    pub pieces: u64,
    pub evals: u64,
    pub sha256: [u8; 32],
    pub mismatches: Vec<Mismatch>,
    pub inverse_failures: Vec<i64>,
}

/// Runs a method over the whole domain on `threads` threads (p is split into
/// contiguous blocks; the digest is taken in p order, so it does not depend on the
/// thread count).
pub fn run(dom: &Domain, era: &Era, method: Method, threads: usize) -> Report {
    let threads = threads.max(1) as u64;
    let per = PERIOD.div_ceil(threads);
    let chunks: Vec<Chunk> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|i| {
                let ps = (i * per).min(PERIOD)..((i + 1) * per).min(PERIOD);
                sc.spawn(move || match method {
                    Method::BlackBox => black_box_pieces(dom, era, ps),
                    Method::ClosedForm => closed_form_pieces(dom, era, ps),
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("proof thread panicked")).collect()
    });
    let mut sha = Sha256::new();
    let mut r = Report { pieces: 0, evals: 0, sha256: [0; 32], mismatches: Vec::new(), inverse_failures: Vec::new() };
    for c in chunks {
        sha.update(&c.bytes);
        r.pieces += c.pieces;
        r.evals += c.evals;
        r.mismatches.extend(c.mismatches);
        r.inverse_failures.extend(c.inverse_failures);
    }
    r.sha256 = sha.finish();
    r
}

/// `days_from_civil` over one full era of dates, at the given era indices (era 4
/// contains 1970). Together with the exact periodicity of the formula (PROOF.md
/// section 3) this covers every date of the range. Returns the failing dates.
pub fn check_inverse_eras(era: &Era, eras: &[i64]) -> Vec<(i128, u8, u8)> {
    let mut bad = Vec::new();
    for &k in eras {
        for w in 0..PERIOD as usize {
            let (y, m, d) = era.at(w);
            let year = 400 * k as i128 + y as i128;
            let want = PERIOD as i128 * k as i128 + w as i128 - EPOCH_FROM_MARCH0 as i128;
            if want < MIN_DAYS as i128 || want > MAX_DAYS as i128 {
                continue;
            }
            if crate::civil::days_from_civil(year as i64, m, d) as i128 != want {
                bad.push((year, m, d));
            }
        }
    }
    bad
}

/// Formats a civil date as `YYYY-MM-DD` with a sign for negative years.
pub fn ymd_string(y: i128, m: u8, d: u8) -> String {
    std::format!("{y}-{m:02}-{d:02}")
}

/// Exhaustive check of `civil_from_days` against the walked calendar on a day range,
/// split over threads. Independent of the piece lemma. Returns (count, mismatches).
pub fn exhaustive(era: &Era, lo: i64, hi: i64, threads: usize) -> (u64, u64) {
    let threads = threads.max(1) as i64;
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|i| {
                sc.spawn(move || {
                    let mut bad = 0u64;
                    let mut n = 0u64;
                    // walk each thread's stride with an incremental calendar position
                    let mut d = lo + i;
                    let z0 = d as i128 + EPOCH_FROM_MARCH0 as i128;
                    let mut k = z0.div_euclid(PERIOD as i128) as i64;
                    let mut w = z0.rem_euclid(PERIOD as i128) as i64;
                    while d <= hi {
                        let (y, m, dd) = era.ymd[w as usize];
                        let got = crate::civil::civil_from_days(d);
                        bad += (got != (400 * k + y as i64, m, dd)) as u64;
                        n += 1;
                        d += threads;
                        w += threads;
                        if w >= PERIOD as i64 {
                            w -= PERIOD as i64;
                            k += 1;
                        }
                    }
                    (n, bad)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a small slice of p the two enumerations agree byte for byte and find no
    /// mismatch. The whole domain runs in `make verify` (`fastdate check-cert`).
    #[test]
    fn methods_agree_on_a_slice() {
        let dom = Domain::joffe64();
        dom.side_conditions().unwrap();
        let era = Era::walk();
        for ps in [0..200u64, 36_400..36_700, 109_500..109_700, 145_900..146_097] {
            let a = black_box_pieces(&dom, &era, ps.clone());
            let b = closed_form_pieces(&dom, &era, ps.clone());
            assert!(a.mismatches.is_empty() && b.mismatches.is_empty(), "{ps:?}");
            assert!(a.inverse_failures.is_empty());
            assert_eq!(a.pieces, b.pieces, "{ps:?}");
            assert!(a.bytes == b.bytes, "{ps:?}");
        }
    }

    /// Extending the domain by one day finds the counterexample just below MIN_DAYS.
    #[test]
    fn one_more_day_fails() {
        let mut dom = Domain::joffe64();
        dom.rev_max += 1;
        let era = Era::walk();
        let p = dom.rev_max % PERIOD;
        let c = closed_form_pieces(&dom, &era, p..p + 1);
        let b = black_box_pieces(&dom, &era, p..p + 1);
        let want = Mismatch { days: MIN_DAYS - 1, got: (-1_890_599_303_900, 2, 29), want: (-1_890_599_303_900, 2, 28) };
        assert_eq!(c.mismatches, std::vec![want.clone()]);
        assert_eq!(b.mismatches, std::vec![want]);
    }

    #[test]
    fn inverse_one_era() {
        assert!(check_inverse_eras(&Era::walk(), &[4]).is_empty());
    }
}
