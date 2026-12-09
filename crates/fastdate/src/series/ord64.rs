//! Piecewise proof of the 64-bit ordinal algorithm ([`ordinal64_with`]), `PROOF.md`
//! section 8. Same method as `crate::proof` (Joffe's 64-bit civil algorithm), in the
//! forward direction.
//!
//! With `day = days + d_shift = 146097*q + p` (`0 <= p < 146097`), for fixed `p`:
//!
//! ```text
//! A = cen - 4q        = floor((p*C1 - q*r1) / 2^64)        non-increasing
//! cpt                 = p*C1 - q*r1 - A*2^64               decreasing while A is fixed
//! ijy = (A mod 4 == 0) || cpt > CUT                         true then false while A is fixed
//! J = p + A - floor(A/4),  jul = 146100q + J
//! B = yrs - 400q      = floor((J*C2 + 100*e2*q) / 2^64)    non-decreasing while A is fixed
//! ypt                 = J*C2 + 100*e2*q - B*2^64           increasing while A, B are fixed
//! O = floor(ypt*1461 / 2^66)                                non-decreasing while A, B are fixed
//! ```
//!
//! where `146097*C1 = 2^66 - r1` and `1461*C2 = 2^66 + e2`. The outputs are
//! `year = 400(q - eras) + B`, `ordinal = O + ijy`, `leap = (B mod 4 == 0) && ijy`, and
//! the calendar gives `400(q - eras) + Y[p]`, `ord[p]`, `leap[p]` for the date `p` days
//! after 0000-01-01. So on a run of `q` with constant `(A, ijy, B, O)` ("piece") the
//! output is right for every `q` iff it is right for one.
//!
//! [`closed_form`] lists the pieces of a `q` window from the formulas. [`check`]
//! evaluates the production function at both ends of every piece: equal invariants at
//! both ends imply equal invariants in between (each one is monotone once the earlier
//! ones are fixed), so the check does not trust the breakpoint arithmetic.

use crate::ordinal::{OrdTrace, Ordinal64Params, ordinal64_with};
use crate::sha256::Sha256;
use std::vec::Vec;

pub const PERIOD: u64 = 146_097;

/// (year in era 0..400, ordinal 1..=366, leap) for day `p` after 0000-01-01, walked
/// day by day.
pub struct OrdEra {
    v: Vec<(u16, u16, bool)>,
}

impl core::fmt::Debug for OrdEra {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "OrdEra({} days)", self.v.len())
    }
}

impl OrdEra {
    pub fn walk() -> OrdEra {
        let leap = |y: u16| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let mut v = Vec::with_capacity(PERIOD as usize);
        let (mut y, mut o) = (0u16, 1u16);
        while v.len() < PERIOD as usize {
            v.push((y, o, leap(y)));
            o += 1;
            if o > 365 + leap(y) as u16 {
                o = 1;
                y += 1;
            }
        }
        assert_eq!((y, o), (400, 1), "one era is 146097 days");
        OrdEra { v }
    }
    pub fn at(&self, p: u64) -> (u16, u16, bool) {
        self.v[p as usize]
    }
}

/// `(A, ijy, B, O)` is constant on `q_lo..=q_hi` for this `p`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub p: u32,
    pub q_lo: u64,
    pub q_hi: u64,
    pub a: i64,
    pub ijy: bool,
    pub b: u64,
    pub o: u64,
}

impl Piece {
    /// 45-byte record: `p:u32, q_lo:u64, q_hi:u64, A:i64, ijy:u8, B:u64, O:u64` (LE).
    pub fn bytes(&self) -> [u8; 45] {
        let mut r = [0u8; 45];
        r[0..4].copy_from_slice(&self.p.to_le_bytes());
        r[4..12].copy_from_slice(&self.q_lo.to_le_bytes());
        r[12..20].copy_from_slice(&self.q_hi.to_le_bytes());
        r[20..28].copy_from_slice(&self.a.to_le_bytes());
        r[28] = self.ijy as u8;
        r[29..37].copy_from_slice(&self.b.to_le_bytes());
        r[37..45].copy_from_slice(&self.o.to_le_bytes());
        r
    }
    /// The output is right on the whole piece.
    pub fn correct(&self, era: &OrdEra) -> bool {
        let (y, o, l) = era.at(self.p as u64);
        self.b == y as u64 && self.o + self.ijy as u64 == o as u64 && (self.b.is_multiple_of(4) && self.ijy) == l
    }
}

/// `(r1, e2)` with `146097*C1 = 2^66 - r1`, `1461*C2 = 2^66 + e2`.
pub fn residues(k: &Ordinal64Params) -> (i128, i128) {
    ((1i128 << 66) - 146_097 * k.cen_mul as i128, 1461 * k.jul_mul as i128 - (1i128 << 66))
}

/// Invariants from the production trace at `(p, q)`.
pub fn invariants(t: &OrdTrace, q: u64) -> (i64, bool, u64, u64) {
    let a = t.cen as i128 - 4 * q as i128;
    let b = t.yrs as i128 - 400 * q as i128;
    let o = (t.ypt as u128 * 1461) >> 66;
    (a as i64, t.ijy, b as u64, o as u64)
}

/// Largest `q` whose `jul` does not wrap (side condition of the lemmas).
pub fn q_dom_max() -> u64 {
    (u64::MAX - 146_100) / 146_100
}

/// Pieces of `p` for `q` in `q_from..=q_to`, from the formulas only.
pub fn closed_form(k: &Ordinal64Params, p: u64, q_from: u64, q_to: u64, mut emit: impl FnMut(Piece)) {
    let (r1, e2) = residues(k);
    assert!(r1 > 0 && e2 > 0);
    let two64: i128 = 1 << 64;
    let pc1 = p as i128 * k.cen_mul as i128;
    let cut = k.cen_cut as i128;
    let mut q = q_from;
    while q <= q_to {
        let qi = q as i128;
        let a = (pc1 - qi * r1).div_euclid(two64);
        let cpt = pc1 - qi * r1 - a * two64;
        // last q with the same A: q*r1 <= pc1 - a*2^64
        let a_end = ((pc1 - a * two64) / r1).min(q_to as i128);
        let ijy = a.rem_euclid(4) == 0 || cpt > cut;
        let ijy_end = if a.rem_euclid(4) == 0 || !ijy {
            a_end
        } else {
            // cpt(q') > cut  <=>  q'*r1 < pc1 - a*2^64 - cut
            let x = pc1 - a * two64 - cut;
            ((x - 1).div_euclid(r1)).min(a_end)
        };
        let j = p as i128 + a - a.div_euclid(4);
        let n = j * k.jul_mul as i128 + 100 * e2 * qi;
        let b = n.div_euclid(two64);
        let ypt = n - b * two64;
        // last q with the same B: J*C2 + 100*e2*q' < (b+1)*2^64
        let b_end = ((b + 1) * two64 - 1 - j * k.jul_mul as i128).div_euclid(100 * e2);
        let o = (ypt * 1461) >> 66;
        // next O boundary: ypt' >= ceil((o+1)*2^66/1461)
        let thr = ((o + 1) * (1i128 << 66) + 1460) / 1461;
        let o_end = qi + (thr - 1 - ypt).div_euclid(100 * e2);
        let end = a_end.min(ijy_end).min(b_end).min(o_end).min(q_to as i128);
        debug_assert!(end >= qi);
        emit(Piece { p: p as u32, q_lo: q, q_hi: end as u64, a: a as i64, ijy, b: b as u64, o: o as u64 });
        if end as u64 == u64::MAX {
            break;
        }
        q = end as u64 + 1;
    }
}

/// The run of correct pieces around `q0` for one `p`: `(first wrong q below, first wrong q above)`.
pub fn run_around(k: &Ordinal64Params, era: &OrdEra, p: u64, q0: u64) -> (Option<u64>, Option<u64>) {
    let mut below: Option<u64> = None;
    let mut above: Option<u64> = None;
    closed_form(k, p, 0, q_dom_max(), |pc| {
        if pc.correct(era) {
            return;
        }
        if pc.q_hi < q0 {
            below = Some(pc.q_hi);
        } else if pc.q_lo >= q0 {
            if above.is_none() {
                above = Some(pc.q_lo);
            }
        } else {
            // a wrong piece containing q0 (only if day 0 itself is wrong)
            below = Some(q0.saturating_sub(1).max(pc.q_lo));
            if above.is_none() {
                above = Some(q0);
            }
        }
    });
    (below, above)
}

/// Exact maximal range `[min_days, max_days]` around day count 0, in `days` (i128).
/// Days below `-d_shift` wrap; they are handled by evaluating the first one directly.
pub fn maximal_range(k: &Ordinal64Params, era: &OrdEra, threads: usize) -> (i128, i128) {
    let day0 = k.d_shift() as i128;
    let per = PERIOD as i128;
    let (lo, hi) = std::sync::Mutex::new((i128::MIN, i128::MAX)).into_inner().unwrap();
    let res = std::sync::Mutex::new((lo, hi));
    let next = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let (mut l, mut h) = (i128::MIN, i128::MAX);
                loop {
                    let p = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if p >= PERIOD {
                        break;
                    }
                    let q0 = (day0 - p as i128 + per - 1).div_euclid(per) as u64; // first q with day >= day0
                    let (b, a) = run_around(k, era, p, q0);
                    if let Some(qb) = b {
                        l = l.max(per * qb as i128 + p as i128 - day0 + 1);
                    }
                    if let Some(qa) = a {
                        h = h.min(per * qa as i128 + p as i128 - day0 - 1);
                    }
                }
                let mut r = res.lock().unwrap();
                r.0 = r.0.max(l);
                r.1 = r.1.min(h);
            });
        }
    });
    let (mut l, h) = res.into_inner().unwrap();
    // below day 0 the day count wraps around 2^64; the lemmas do not cover it
    l = l.max(-day0);
    (l, h)
}

/// Result of [`check`].
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub pieces: u64,
    pub sha256: [u8; 32],
    /// Pieces whose closed-form output is wrong.
    pub wrong: Vec<Piece>,
    /// Pieces where the production function disagrees with the closed form at an end.
    pub black_box_failures: Vec<(Piece, u64)>,
    pub evaluations: u64,
}

/// `q` window of `p` covering `days in [min_days, max_days]`.
pub fn window(k: &Ordinal64Params, p: u64, min_days: i128, max_days: i128) -> Option<(u64, u64)> {
    let per = PERIOD as i128;
    let d0 = k.d_shift() as i128;
    let (day_lo, day_hi) = (min_days + d0, max_days + d0);
    let q_lo = (day_lo - p as i128 + per - 1).div_euclid(per);
    let q_hi = (day_hi - p as i128).div_euclid(per);
    if q_lo > q_hi { None } else { Some((q_lo as u64, q_hi as u64)) }
}

/// Enumerates the pieces of `[min_days, max_days]`, checks each against the calendar
/// and, at both ends, against the production function.
pub fn check(k: &Ordinal64Params, era: &OrdEra, min_days: i128, max_days: i128, threads: usize) -> Report {
    let chunk = PERIOD.div_ceil(threads.max(1) as u64 * 8);
    let parts: Vec<(u64, u64)> = (0..PERIOD).step_by(chunk as usize).map(|a| (a, (a + chunk).min(PERIOD))).collect();
    let next = std::sync::atomic::AtomicU64::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as usize;
                    if i >= parts.len() {
                        break;
                    }
                    let (pa, pb) = parts[i];
                    let mut bytes = Vec::new();
                    let mut rep = Report::default();
                    for p in pa..pb {
                        let Some((q_lo, q_hi)) = window(k, p, min_days, max_days) else { continue };
                        let mut expect = q_lo;
                        closed_form(k, p, q_lo, q_hi, |pc| {
                            assert_eq!(pc.q_lo, expect, "pieces tile the window");
                            expect = pc.q_hi.wrapping_add(1);
                            rep.pieces += 1;
                            bytes.extend_from_slice(&pc.bytes());
                            if !pc.correct(era) {
                                rep.wrong.push(pc);
                            }
                            for q in [pc.q_lo, pc.q_hi] {
                                let days = (PERIOD as i128 * q as i128 + p as i128 - k.d_shift() as i128) as i64;
                                let t = ordinal64_with(k, days);
                                rep.evaluations += 1;
                                if invariants(&t, q) != (pc.a, pc.ijy, pc.b, pc.o) || t.day != PERIOD * q + p {
                                    rep.black_box_failures.push((pc, q));
                                }
                            }
                        });
                        assert_eq!(expect, q_hi + 1, "pieces cover the window");
                    }
                    results.lock().unwrap().push((i, bytes, rep));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut h = Sha256::new();
    let mut out = Report::default();
    for (_, bytes, rep) in results {
        h.update(&bytes);
        out.pieces += rep.pieces;
        out.evaluations += rep.evaluations;
        out.wrong.extend(rep.wrong);
        out.black_box_failures.extend(rep.black_box_failures);
    }
    out.sha256 = h.finish();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ordinal::{ORDINAL64, ORDINAL64_PUBLISHED};

    #[test]
    fn closed_form_matches_production_on_a_slice() {
        let era = OrdEra::walk();
        for k in [ORDINAL64, ORDINAL64_PUBLISHED] {
            let rep = check(&k, &era, -3_000_000, 3_000_000, 2);
            assert!(rep.wrong.is_empty() && rep.black_box_failures.is_empty());
            for d in (-3_000_000i64..3_000_000).step_by(7919) {
                let t = ordinal64_with(&k, d);
                assert_eq!((t.year as i128, t.ordinal as u32, t.leap), super::super::ordinal_ref(d as i128), "{d}");
            }
        }
    }
}
