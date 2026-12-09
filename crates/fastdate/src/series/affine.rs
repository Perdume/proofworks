//! Exact ranges of multiply-add-shift functions by residue classes (`PROOF.md` section 6).
//!
//! A function of the form `v(x) = x*M + Z + sum(floor(x / 2^s_i))  (mod 2^w)` whose
//! correct output depends only on `x mod P` (P a multiple of the reference period and
//! of every `2^s_i`) is affine on each residue class: with `x = P*t + s`,
//!
//! ```text
//! v = c_s + d*t  (mod 2^w),   c_s = s*M + Z + sum(floor(s / 2^s_i)),   d = P*M + sum(P / 2^s_i)
//! ```
//!
//! exactly, for every integer `t` (negative too). The output is correct iff `v` lies in
//! an interval `[a, b)` that depends only on `s`. Lifting `v` to the integer
//! `U(t) = c_s + d*t`, the correct `t` near `t0` form one run that ends where `U`
//! leaves `[a + k*2^w, b + k*2^w)`, which is a division. Doing this for each of the
//! `P` classes gives the largest interval around `x0` on which the function is
//! correct, and its first counterexamples on both sides, without evaluating the
//! function at all. The checker then evaluates the real function at every run end
//! and every counterexample.

use std::vec::Vec;

/// One residue class `x = P*t + s`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub s: u64,
    /// `c_s mod 2^w`
    pub c: u128,
    /// slope, as the representative of `d mod 2^w` in `(-2^(w-1), 2^(w-1)]`
    pub d: i128,
    /// correct iff `v in [a, b)`; `a = 0, b = 2^w` means always correct
    pub a: u128,
    pub b: u128,
    /// `t` range of the class inside the domain
    pub t_min: i128,
    pub t_max: i128,
    /// first element at or above `x0`
    pub t0: i128,
    /// the run around `x0`: `t_lo..=t_hi` are all correct (empty if `t_lo > t_hi`)
    pub t_lo: i128,
    pub t_hi: i128,
}

/// The affine form of a function and its domain.
#[derive(Clone, Debug)]
pub struct AffineForm {
    pub w: u32,
    /// Period of the classes.
    pub p: u64,
    pub m: u128,
    pub z: u128,
    pub shifts: Vec<u32>,
    pub dom_lo: i128,
    pub dom_hi: i128,
    pub x0: i128,
}

/// Result of [`prove`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    /// Largest interval around `x0` on which every input is correct.
    pub lo: i128,
    pub hi: i128,
    /// First counterexample below `lo` / above `hi`, if the domain has one.
    pub fail_below: Option<i128>,
    pub fail_above: Option<i128>,
}

impl AffineForm {
    pub fn modulus(&self) -> u128 {
        1u128 << self.w
    }

    /// `c_s` and `d` from the formulas in the module comment.
    pub fn class_coeffs(&self, s: u64) -> (u128, i128) {
        let m2 = self.modulus() as i128;
        let mut c = s as i128 * self.m as i128 + self.z as i128;
        let mut d = self.p as i128 * self.m as i128;
        for &k in &self.shifts {
            assert!(self.p.is_multiple_of(1u64 << k), "P must be a multiple of 2^shift");
            c += (s >> k) as i128;
            d += (self.p >> k) as i128;
        }
        let c = c.rem_euclid(m2) as u128;
        let mut d = d.rem_euclid(m2);
        if d > m2 / 2 {
            d -= m2;
        }
        (c, d)
    }
}

/// `true` iff `U(t) mod 2^w` is in `[a, b)`.
fn ok(c: u128, d: i128, a: u128, b: u128, w: u32, t: i128) -> bool {
    let v = (c as i128 + d * t).rem_euclid(1i128 << w) as u128;
    a <= v && v < b
}

/// Largest `t' >= t` (and `<= t_max`) with every `t..=t'` correct; `t` must be correct.
fn run_up(c: u128, d: i128, a: u128, b: u128, w: u32, mut t: i128, t_max: i128) -> i128 {
    let m2 = 1i128 << w;
    loop {
        let u = c as i128 + d * t;
        let k = (u - a as i128).div_euclid(m2);
        let (lo, hi) = (a as i128 + k * m2, b as i128 + k * m2); // U(t) in [lo, hi)
        let end = if d > 0 {
            t + (hi - 1 - u) / d
        } else if d < 0 {
            t + (u - lo) / (-d)
        } else {
            t_max
        };
        if end >= t_max {
            return t_max;
        }
        // `end + 1` left the lifted interval; it may have jumped into the next one
        // only if |d| is huge. Continue in that case.
        if !ok(c, d, a, b, w, end + 1) {
            return end;
        }
        t = end + 1;
    }
}

/// Smallest `t' <= t` (and `>= t_min`) with every `t'..=t` correct; `t` must be correct.
fn run_down(c: u128, d: i128, a: u128, b: u128, w: u32, t: i128, t_min: i128) -> i128 {
    // Mirror: t -> -t flips the sign of d.
    -run_up(c, -d, a, b, w, -t, -t_min)
}

/// Exact maximal interval around `x0`. `interval(s)` gives `[a, b)` for class `s`.
pub fn prove(f: &AffineForm, interval: impl Fn(u64) -> (u128, u128)) -> (Range, Vec<Class>) {
    let p = f.p as i128;
    let mut classes = Vec::with_capacity(f.p as usize);
    let (mut lo, mut hi) = (f.dom_lo, f.dom_hi);
    let (mut fail_below, mut fail_above): (Option<i128>, Option<i128>) = (None, None);
    for s in 0..f.p {
        let (c, d) = f.class_coeffs(s);
        let (a, b) = interval(s);
        let si = s as i128;
        let t_min = div_ceil(f.dom_lo - si, p);
        let t_max = (f.dom_hi - si).div_euclid(p);
        let t0 = div_ceil(f.x0 - si, p);
        let up_ok = t0 <= t_max && ok(c, d, a, b, f.w, t0);
        let down_ok = t0 > t_min && ok(c, d, a, b, f.w, t0 - 1);
        let t_hi = if up_ok { run_up(c, d, a, b, f.w, t0, t_max) } else { t0 - 1 };
        let t_lo = if down_ok { run_down(c, d, a, b, f.w, t0 - 1, t_min) } else { t0 };
        if t_hi < t_max {
            let x = p * (t_hi + 1) + si;
            fail_above = Some(fail_above.map_or(x, |y| y.min(x)));
            hi = hi.min(x - 1);
        }
        if t_lo > t_min {
            let x = p * (t_lo - 1) + si;
            fail_below = Some(fail_below.map_or(x, |y| y.max(x)));
            lo = lo.max(x + 1);
        }
        let cl = Class { s, c, d, a, b, t_min, t_max, t0, t_lo, t_hi };
        classes.push(cl);
    }
    (Range { lo, hi, fail_below, fail_above }, classes)
}

fn div_ceil(a: i128, b: i128) -> i128 {
    -((-a).div_euclid(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// x*M mod 2^8 >> 5 for M = 37 = ceil(256/7): compare with brute force.
    #[test]
    fn matches_brute_force_on_8_bits() {
        for z in [0u128, 3, 20, 37, 100, 200] {
            let f = AffineForm { w: 8, p: 7, m: 37, z, shifts: Vec::new(), dom_lo: -128, dom_hi: 127, x0: 0 };
            let target = |s: u64| ((s as i128).rem_euclid(7)) as u128; // rd mod 7
            let (r, _) = prove(&f, |s| (target(s) * 32, target(s) * 32 + 32));
            let good = |x: i128| (((x * 37 + z as i128).rem_euclid(256)) >> 5) == x.rem_euclid(7);
            if !good(0) {
                assert!(r.lo > r.hi);
                continue;
            }
            let mut lo = 0;
            while lo > -128 && good(lo - 1) {
                lo -= 1;
            }
            let mut hi = 0;
            while hi < 127 && good(hi + 1) {
                hi += 1;
            }
            assert_eq!((r.lo, r.hi), (lo, hi), "z = {z}");
            assert_eq!(r.fail_below, if lo > -128 { Some(lo - 1) } else { None });
            assert_eq!(r.fail_above, if hi < 127 { Some(hi + 1) } else { None });
        }
    }
}
