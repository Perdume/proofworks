//! Boundary-hard inputs for any shortest float formatter.
//!
//! In a regular binade with value `v = sig * 2^e` and `10^k <= 2^e < 10^(k+1)`,
//! every exact shortest decision is a comparison of `phi = frac(v / 10^(k+1))`
//! with a fixed point: the lower and upper interval ends (`delta` and
//! `1 - delta`, `delta = 2^(e-1) / 10^(k+1)`) and the ten digit midpoints
//! `(2j+1)/20`. A formatter's approximations bite where `phi` is closest to
//! those points, whatever its own constants are. For every binade and every
//! such point this module finds the significand just below and just above it
//! (exact search with floor_sum over `sig * N mod D`, `2^e / 10^(k+1) = N/D`).

use alloc::vec::Vec;

use crate::bigint::{Big, count_mod_window, solve_mod_window};
use crate::reference::{Decimal, Ties, shortest_with};
use crate::zmij::{Width, compute_dec_exp};

/// One corpus entry.
#[derive(Clone, Debug)]
pub struct Hard {
    /// Positive bit pattern (f64 or f32).
    pub bits: u64,
    /// Shortest, ties to even.
    pub even: Decimal,
    /// Shortest, ties away from zero (std); equal to `even` off ties.
    pub up: Decimal,
    /// Which decision point: 0 = lower end, 1 = upper end, 2..=11 = digit midpoint j+2.
    pub point: u8,
    /// -1: just below the point, +1: just above, 0: exactly on it.
    pub side: i8,
    /// floor(log2(1 / |phi - point|)), 999 when exact: how close the decision is.
    pub closeness: u32,
}

fn nearest(n_mod: &Big, d: &Big, s_lo: u64, s_hi: u64, target: &Big, below: bool) -> Option<u64> {
    // Search [target - w, target] (below) or [target, target + w] (above) with
    // w doubling from about the expected gap D / 2^56.
    let (blo, bhi) = (Big::from_u64(s_lo), Big::from_u64(s_hi));
    let dm1 = d.sub_u64(1);
    let mut w = d.shr(56);
    if w.is_zero() {
        w = Big::one();
    }
    loop {
        let (lo, hi) = if below {
            (if *target >= w { target.sub(&w) } else { Big::zero() }, target.clone())
        } else {
            (target.clone(), core::cmp::min(target.add(&w), dm1.clone()))
        };
        if lo <= hi {
            let c = count_mod_window(n_mod, d, &blo, &bhi, &lo, &hi);
            if !c.is_zero() {
                if c <= Big::from_u64(64) {
                    let sols = solve_mod_window(n_mod, d, &blo, &bhi, &lo, &hi, 64)?;
                    // closest residue to the target
                    return sols.into_iter().min_by_key(|s| {
                        let y = Big::from_u64(s.to_u64().unwrap()).mul(n_mod).rem(d);
                        if y >= *target { y.sub(target) } else { target.sub(&y) }
                    }).and_then(|s| s.to_u64());
                }
                // A cluster (small D): step residues outward from the target and
                // take the smallest significand of the first occupied class.
                let inv = crate::cert::inv_mod(n_mod, d);
                let mut y = target.clone();
                for _ in 0..64 {
                    let s0 = y.mul(&inv).rem(d);
                    let first = if s0 >= blo { s0 } else { s0.add(&blo.sub(&s0).add(d).sub_u64(1).div(d).mul(d)) };
                    if first <= bhi {
                        return first.to_u64();
                    }
                    if below {
                        if y.is_zero() {
                            return None;
                        }
                        y = y.sub_u64(1);
                    } else {
                        y = y.add_u64(1);
                        if y > dm1 {
                            return None;
                        }
                    }
                }
                return None;
            }
        }
        if (below && w > *target) || (!below && target.add(&w) >= dm1) {
            return None;
        }
        w = w.shl(1);
    }
}

/// The hard cases of one binade of `width` (raw exponent, significand range).
pub fn binade(width: Width, raw: i32, s_lo: u64, s_hi: u64) -> Vec<Hard> {
    let e = raw - width.exp_offset();
    let k = compute_dec_exp(e, true);
    let a2 = e - (k + 1);
    let a5 = -(k + 1);
    let mut nn = Big::one();
    let mut dd = Big::one();
    if a2 >= 0 { nn = nn.shl(a2 as u32) } else { dd = dd.shl((-a2) as u32) }
    if a5 >= 0 { nn = nn.mul(&Big::pow(5, a5 as u32)) } else { dd = dd.mul(&Big::pow(5, (-a5) as u32)) }
    let n_mod = nn.rem(&dd);
    // Points as fractions of D: delta*D = N/2, (1-delta)*D, (2j+1)*D/20.
    let mut points: Vec<(Big, Big)> = Vec::new(); // (numerator, denominator) of point * D
    points.push((nn.clone(), Big::from_u64(2)));
    points.push((dd.shl(1).sub(&nn), Big::from_u64(2)));
    for j in 0..10u64 {
        points.push((dd.mul_u64(2 * j + 1), Big::from_u64(20)));
    }
    let sb = width.sig_bits();
    let mut out = Vec::new();
    for (pi, (pn, pd)) in points.iter().enumerate() {
        let (fl, rem) = pn.divrem(pd);
        if fl >= dd {
            continue;
        }
        for below in [true, false] {
            let target = if below || rem.is_zero() { fl.clone() } else { fl.add_u64(1) };
            let Some(sig) = nearest(&n_mod, &dd, s_lo, s_hi, &target, below) else { continue };
            // phi*D = y; distance |y - point*D| = |y*pd - pn| / pd, relative to D.
            let y = Big::from_u64(sig).mul(&n_mod).rem(&dd);
            let num = y.mul(pd);
            let (dist, side) = match num.cmp(pn) {
                core::cmp::Ordering::Less => (pn.sub(&num), -1i8),
                core::cmp::Ordering::Greater => (num.sub(pn), 1),
                core::cmp::Ordering::Equal => (Big::zero(), 0),
            };
            let closeness = if dist.is_zero() { 999 } else { (dd.mul(pd).bits() as i64 - dist.bits() as i64).max(0) as u32 };
            // raw 1 with sig < 2^sb is the subnormal range (exponent field 0).
            let bits = (((raw - 1) as u64) << sb) + sig;
            let q = e;
            let even = shortest_with(sig, q, false, Ties::Even);
            let up = shortest_with(sig, q, false, Ties::Up);
            out.push(Hard { bits, even, up, point: pi as u8, side, closeness });
        }
    }
    out.sort_by_key(|h| (h.bits, h.point));
    out.dedup_by_key(|h| h.bits);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_cases_are_close_to_their_points() {
        // Far from 2^0, values and decimal cut points share no small common
        // structure: a random significand sits about 2^0 relative ulps away from
        // a point, the nearest of 2^52 significands about 2^-52 ulps away.
        for raw in [600, 1500] {
            let hs = binade(Width::F64, raw, 1 << 52, (1 << 53) - 1);
            assert!(hs.len() >= 12);
            assert!(hs.iter().all(|h| h.closeness >= 45), "raw {raw}: {hs:?}");
        }
    }

    #[test]
    fn integer_binades_hit_cut_points_exactly() {
        // In [2^62, 2^63) every value is an integer, so some interval endpoint is
        // exactly a short decimal; lexical-core 1.0.6 misses such endpoints.
        let hs = binade(Width::F64, 1075 + 10, (1 << 52) + 1, (1 << 53) - 1);
        let exact: Vec<u64> = hs.iter().filter(|h| h.closeness == 999).map(|h| h.bits).collect();
        assert!(exact.contains(&0x43d0_0000_0000_01ba), "{exact:x?}");
        let h = hs.iter().find(|h| h.bits == 0x43d0_0000_0000_01ba).unwrap();
        assert_eq!((h.even.digits, h.even.exp), (461168601842784, 4));
    }
}
