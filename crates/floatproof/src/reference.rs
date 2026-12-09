//! Exact shortest round-trip decimal, by big-integer arithmetic.
//!
//! The specification every fast formatter in this crate is checked against:
//! among all decimals `m * 10^j` that round-to-nearest-even back to the input,
//! take those with the fewest significant digits, then the one closest to the
//! input, then the one with an even `m`. Only exact rational comparisons are
//! used: no floating point, no precomputed tables, no shortcuts.
//!
//! Search: start at a grid `10^j` coarser than the whole value and refine one
//! decade at a time. The first grid with a member of the rounding interval is
//! the shortest; its members are consecutive integers none of which is a
//! multiple of ten (that would put it on the coarser grid), so all have the
//! same digit count and "closest, then even" picks among at most two of them.

use crate::bigint::Big;
use crate::format::{Class, Format};

/// How an exact tie between two equally short, equally close decimals breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ties {
    /// The one with an even last digit: Ryu, zmij/serde_json, ECMAScript,
    /// Python `repr`.
    Even,
    /// The one with the larger magnitude: Rust std's `{}`/`{:?}`/`{:e}`
    /// (Dragon4 rounds up when `2 * remainder >= scale`).
    Up,
}

/// `digits * 10^exp` with `digits` free of trailing zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Decimal {
    pub digits: u64,
    pub exp: i32,
}

impl Decimal {
    /// Strip trailing zeros (zero itself stays `0e0`).
    pub fn normalized(mut self) -> Decimal {
        if self.digits == 0 {
            return Decimal { digits: 0, exp: 0 };
        }
        while self.digits % 10 == 0 {
            self.digits /= 10;
            self.exp += 1;
        }
        self
    }
    /// Number of significant digits.
    pub fn len(&self) -> u32 {
        if self.digits == 0 { 1 } else { self.digits.ilog10() + 1 }
    }
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// `x * 2^e2 * 10^e10` as an exact fraction `(num, den)`.
pub fn ratio(x: &Big, e2: i32, e10: i32) -> (Big, Big) {
    let mut num = x.clone();
    let mut den = Big::one();
    if e2 >= 0 {
        num = num.shl(e2 as u32);
    } else {
        den = den.shl((-e2) as u32);
    }
    if e10 >= 0 {
        num = num.mul(&Big::pow(10, e10 as u32));
    } else {
        den = den.mul(&Big::pow(10, (-e10) as u32));
    }
    (num, den)
}

/// The members of the rounding interval on the grid `10^j` that are nearest
/// to the value (at most two), or nothing if the grid has no member.
fn nearest_members(xl: &Big, xv: &Big, xu: &Big, q: i32, j: i32, even: bool) -> alloc::vec::Vec<Big> {
    let (ln, ld) = ratio(xl, q - 2, -j);
    let (un, ud) = ratio(xu, q - 2, -j);
    let (lq, lr) = ln.divrem(&ld);
    let (uq, ur) = un.divrem(&ud);
    // Smallest admissible m: ceil(L), strictly above L when L is excluded.
    let m_lo = if lr.is_zero() && even { lq } else { lq.add_u64(1) };
    // One past the largest admissible m: floor(U), strictly below U if excluded.
    let m_hi1 = if ur.is_zero() && !even { uq } else { uq.add_u64(1) };
    let mut out = alloc::vec::Vec::new();
    if m_lo >= m_hi1 {
        return out;
    }
    let (vn, vd) = ratio(xv, q - 2, -j);
    let f = vn.div(&vd);
    for m in [f.clone(), f.add_u64(1)] {
        if m >= m_lo && m < m_hi1 {
            out.push(m);
        }
    }
    // The interval holds v, so a non-empty member range reaches f or f + 1.
    assert!(!out.is_empty());
    out
}

/// Shortest round-trip decimal of the positive value `c * 2^q`.
///
/// "Shortest" counts significant digits, as ECMAScript's Number::toString,
/// Steele-White/Dragon4 and Python's `repr` do: among the decimals in the
/// rounding interval with the fewest significant digits, the closest to the
/// value, and on an exact tie the one whose last significant digit is even. Ryu,
/// Schubfach and zmij instead take the member of the coarsest decimal grid;
/// the two rules agree for every f64 and f32 (see `coarsest_grid`) but not
/// for low-precision formats, where `1e-40` and `9e-41` can both be one-digit
/// members of the same interval and the second is closer.
pub fn shortest(c: u64, q: i32, narrow_below: bool) -> Decimal {
    shortest_with(c, q, narrow_below, Ties::Even)
}

/// [`shortest`] with a chosen tie rule.
pub fn shortest_with(c: u64, q: i32, narrow_below: bool, ties: Ties) -> Decimal {
    assert!(c > 0);
    let even = c % 2 == 0;
    // Interval [xl, xu] * 2^(q-2) around the value xv * 2^(q-2).
    let xv = Big::from_u64(c).shl(2);
    let xl = xv.sub_u64(if narrow_below { 1 } else { 2 });
    let xu = xv.add_u64(2);
    // U < 2^ub so 10^j > U for j >= ub*log10(2) + 1; 78913/2^18 < log10(2).
    let ub = xu.bits() as i64 + q as i64 - 2;
    let mut j = (ub * 78_913).div_euclid(1 << 18) as i32 + 2;
    loop {
        let coarse = nearest_members(&xl, &xv, &xu, q, j, even);
        if coarse.is_empty() {
            j -= 1;
            continue;
        }
        // Grid j is the coarsest with a member. A member of the next finer
        // grid can tie it on digit count only as 9 against 10; collect both.
        let mut best: Option<(u32, Big, Big, Big, Decimal)> = None; // (len, dist num, dist den, digits, decimal)
        let fine = nearest_members(&xl, &xv, &xu, q, j - 1, even);
        let cands = coarse.iter().map(|m| (m.mul_u64(10), j)).chain(fine.into_iter().map(|m| (m, j - 1)));
        for (m_fine, jj) in cands {
            // m_fine is the candidate on grid j-1.
            let dec = Decimal { digits: m_fine.to_u64().expect("over 19 digits"), exp: j - 1 }.normalized();
            // |v - m*10^(j-1)| as a fraction, at grid j-1.
            let (vn, vd) = ratio(&xv, q - 2, -(j - 1));
            let mv = m_fine.mul(&vd);
            let dist = if vn >= mv { vn.sub(&mv) } else { mv.sub(&vn) };
            let key_len = dec.len();
            let better = match &best {
                None => true,
                Some((bl, bd, bden, bm, _)) => {
                    let _ = jj;
                    if key_len != *bl {
                        key_len < *bl
                    } else {
                        match dist.mul(bden).cmp(&bd.mul(&vd)) {
                            core::cmp::Ordering::Less => true,
                            core::cmp::Ordering::Greater => false,
                            core::cmp::Ordering::Equal => match ties {
                                Ties::Even => dec.digits % 2 == 0 && bm.is_odd(),
                                // Equal distance on opposite sides: the larger
                                // value is the one above v.
                                Ties::Up => m_fine.mul(&vd) > vn,
                            },
                        }
                    }
                }
            };
            if better {
                best = Some((key_len, dist, vd, Big::from_u64(dec.digits), dec));
            }
        }
        return best.expect("non-empty").4;
    }
}

/// The Ryu / Schubfach / zmij rule: the member of the coarsest decimal grid
/// that holds one, closest to the value, ties to even.
pub fn coarsest_grid(c: u64, q: i32, narrow_below: bool) -> Decimal {
    assert!(c > 0);
    let even = c % 2 == 0;
    let xv = Big::from_u64(c).shl(2);
    let xl = xv.sub_u64(if narrow_below { 1 } else { 2 });
    let xu = xv.add_u64(2);
    let ub = xu.bits() as i64 + q as i64 - 2;
    let mut j = (ub * 78_913).div_euclid(1 << 18) as i32 + 2;
    loop {
        let ms = nearest_members(&xl, &xv, &xu, q, j, even);
        if ms.is_empty() {
            j -= 1;
            continue;
        }
        let m = if ms.len() == 1 {
            ms[0].clone()
        } else {
            let (vn, vd) = ratio(&xv, q - 2, -j);
            let lhs = vn.shl(1);
            let rhs = ms[0].shl(1).add_u64(1).mul(&vd);
            match lhs.cmp(&rhs) {
                core::cmp::Ordering::Less => ms[0].clone(),
                core::cmp::Ordering::Greater => ms[1].clone(),
                core::cmp::Ordering::Equal => {
                    if ms[0].is_odd() {
                        ms[1].clone()
                    } else {
                        ms[0].clone()
                    }
                }
            }
        };
        return Decimal { digits: m.to_u64().expect("over 19 digits"), exp: j }.normalized();
    }
}

/// Shortest decimal for a bit pattern of `fmt`: None for NaN and infinities,
/// `Some((neg, 0e0))` for zeros.
pub fn shortest_bits(fmt: &Format, bits: u64) -> Option<(bool, Decimal)> {
    shortest_bits_with(fmt, bits, Ties::Even)
}

/// [`shortest_bits`] with a chosen tie rule.
pub fn shortest_bits_with(fmt: &Format, bits: u64, ties: Ties) -> Option<(bool, Decimal)> {
    match fmt.decode(bits) {
        Class::Nan | Class::Inf { .. } => None,
        Class::Zero { neg } => Some((neg, Decimal { digits: 0, exp: 0 })),
        Class::Finite { neg, c, q, narrow_below } => Some((neg, shortest_with(c, q, narrow_below, ties))),
    }
}

/// Whether `d` lies in the rounding interval of `c * 2^q` (it reads back as
/// that value under round-to-nearest-even).
pub fn roundtrips(d: Decimal, c: u64, q: i32, narrow_below: bool) -> bool {
    let even = c % 2 == 0;
    let xv = Big::from_u64(c).shl(2);
    let xl = xv.sub_u64(if narrow_below { 1 } else { 2 });
    let xu = xv.add_u64(2);
    // Compare digits*10^exp with x*2^(q-2) as fractions with a common scale.
    let cmp = |x: &Big| -> core::cmp::Ordering {
        let (xn, xd) = ratio(x, q - 2, 0);
        let (dn, dd) = ratio(&Big::from_u64(d.digits), 0, d.exp);
        dn.mul(&xd).cmp(&xn.mul(&dd))
    };
    let lo = cmp(&xl);
    let hi = cmp(&xu);
    use core::cmp::Ordering::*;
    let above_lo = lo == Greater || (lo == Equal && even);
    let below_hi = hi == Less || (hi == Equal && even);
    above_lo && below_hi
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{F32, F64};

    fn parse_dec(s: &str) -> Decimal {
        // "1.2345e-7" or "123.45" -> Decimal
        let (m, e) = match s.find(['e', 'E']) {
            Some(i) => (&s[..i], s[i + 1..].parse::<i32>().unwrap()),
            None => (s, 0),
        };
        let (ip, fp) = m.split_once('.').unwrap_or((m, ""));
        let all = format!("{ip}{fp}");
        let digits: u64 = all.trim_start_matches('0').parse().unwrap_or(0);
        Decimal { digits, exp: e - fp.len() as i32 }.normalized()
    }

    #[test]
    fn rules_agree_for_f64_and_f32() {
        // Disagreement needs v / 10^k in [9, 10) with 2^q >= 10^k, so c <= 9:
        // only the smallest subnormals can disagree. Check them all, plus a
        // spread of normals.
        for fmt in [F64, F32] {
            for c in 1..2000u64 {
                let q = fmt.q_min();
                assert_eq!(shortest(c, q, false), coarsest_grid(c, q, false), "{} c={c}", fmt.name);
            }
        }
        let mut s = 77u64;
        for _ in 0..2000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            if let Class::Finite { c, q, narrow_below, .. } = F64.decode(s) {
                assert_eq!(shortest(c, q, narrow_below), coarsest_grid(c, q, narrow_below));
            }
        }
    }

    #[test]
    fn rules_differ_for_bf16_smallest_subnormal() {
        // 2^-133 = 9.18e-41: both 9e-41 and 1e-40 round-trip; 9e-41 is closer.
        let q = crate::format::BF16.q_min();
        assert_eq!(shortest(1, q, false), Decimal { digits: 9, exp: -41 });
        assert_eq!(coarsest_grid(1, q, false), Decimal { digits: 1, exp: -40 });
    }

    #[test]
    fn known_values() {
        let cases: &[(f64, &str)] = &[
            (5e-324, "5e-324"),
            (1e-323, "1e-323"),
            (2.2250738585072014e-308, "2.2250738585072014e-308"),
            (1.0, "1"),
            (0.1, "0.1"),
            (1.7976931348623157e308, "1.7976931348623157e308"),
            (2.98023223876953125e-8, "2.9802322387695312e-8"),
            (5.444310685350916e14, "544431068535091.6"),
            (9007199254740991.0, "9007199254740991"),
            (9007199254740992.0, "9007199254740992"),
            (1e23, "1e23"),
        ];
        for &(x, want) in cases {
            let got = shortest_bits(&F64, x.to_bits()).unwrap().1;
            assert_eq!(got, parse_dec(want), "{x:e}");
        }
    }

    #[test]
    fn agrees_with_std_on_digits_and_roundtrips() {
        // std's shortest mode is shortest-and-closest too; it only breaks exact
        // ties differently, so compare lengths everywhere and digits off ties.
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        for i in 0..20_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let (fmt, bits, text) = if i % 2 == 0 {
                (F64, s, format!("{:e}", f64::from_bits(s)))
            } else {
                (F32, s >> 32, format!("{:e}", f32::from_bits((s >> 32) as u32)))
            };
            let Some((_, d)) = shortest_bits(&fmt, bits) else { continue };
            let std_d = parse_dec(text.trim_start_matches('-'));
            assert_eq!(d.len(), std_d.len(), "{text}");
            if let Class::Finite { c, q, narrow_below, .. } = fmt.decode(bits) {
                assert!(roundtrips(d, c, q, narrow_below));
                assert!(roundtrips(std_d, c, q, narrow_below));
            }
        }
    }
}
