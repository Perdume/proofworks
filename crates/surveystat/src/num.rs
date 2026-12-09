//! Figures as the report writes them.
use crate::math::{abs, fract};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// `x` with `digits` decimals, half up (away from zero): 2.25 → 2.3,
/// 3.845 → 3.85, never to the even side. Rounds the shortest decimal that
/// reads back as `x`, so values stored a hair under the half (3.845 is
/// 3.84499… in binary) still go up. `-` for a value that is not finite.
pub fn round_half_up(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return "-".into();
    }
    let neg = x < 0.0;
    let mut s = String::new();
    let _ = write!(s, "{}", abs(x));
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s.as_str(), ""),
    };
    let mut dv: Vec<u8> =
        int.bytes().chain(frac.bytes().chain(core::iter::repeat(b'0')).take(digits)).map(|b| b - b'0').collect();
    let up = frac.as_bytes().get(digits).is_some_and(|&b| b >= b'5');
    if up {
        let mut i = dv.len();
        loop {
            if i == 0 {
                dv.insert(0, 1);
                break;
            }
            i -= 1;
            if dv[i] == 9 {
                dv[i] = 0;
            } else {
                dv[i] += 1;
                break;
            }
        }
    }
    let il = dv.len() - digits;
    let body: String = dv.iter().map(|d| char::from(b'0' + d)).collect();
    let mut out = String::new();
    if neg && body.bytes().any(|b| b != b'0') {
        out.push('-');
    }
    out.push_str(&body[..il]);
    if digits > 0 {
        out.push('.');
        out.push_str(&body[il..]);
    }
    out
}

/// A share as a percentage with one decimal, half up (`0.0` when `d` is 0).
pub fn pct(n: usize, d: usize) -> String {
    if d == 0 { "0.0".into() } else { round_half_up(n as f64 * 100.0 / d as f64, 1) }
}

/// A score as written in the report: whole numbers bare, else two decimals.
pub fn score_text(x: f64) -> String {
    if x.is_finite() && fract(x) == 0.0 && abs(x) < 1e15 {
        let mut s = String::new();
        let _ = write!(s, "{}", x as i64);
        s
    } else {
        round_half_up(x, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_half_up() {
        assert_eq!(round_half_up(2.25, 1), "2.3");
        assert_eq!(round_half_up(2.35, 1), "2.4");
        assert_eq!(round_half_up(3.845, 2), "3.85");
        assert_eq!(round_half_up(0.125, 2), "0.13");
        assert_eq!(round_half_up(9.995, 2), "10.00");
        assert_eq!(round_half_up(-1.25, 1), "-1.3");
        assert_eq!(round_half_up(-0.04, 1), "0.0");
        assert_eq!(round_half_up(1e-7, 2), "0.00");
        assert_eq!(round_half_up(12.0, 0), "12");
        assert_eq!(round_half_up(f64::NAN, 2), "-");
        assert_eq!(pct(1, 8), "12.5");
        assert_eq!(pct(1, 16), "6.3");
        assert_eq!(pct(1, 3), "33.3");
        assert_eq!(pct(2, 3), "66.7");
        assert_eq!(pct(0, 0), "0.0");
        assert_eq!(score_text(4.0), "4");
        assert_eq!(score_text(3.456), "3.46");
    }
}
