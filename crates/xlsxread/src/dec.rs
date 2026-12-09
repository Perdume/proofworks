//! Decimal digits of a double the way Excel sees them: 15 significant digits, then
//! rounding half away from zero at the displayed place (so 2.675 shows as 2.68 with two
//! decimals, though the double is 2.67499999…).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A non-negative number as `0.d₁d₂… × 10^exp` with at most 15 digits and no trailing
/// zeros; zero has no digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dec {
    /// ASCII digits, first one non-zero.
    pub digits: Vec<u8>,
    /// Digits before the decimal point (may be zero or negative).
    pub exp: i32,
}

impl Dec {
    /// `|v|` to 15 significant digits. `v` must be finite.
    pub fn of(v: f64) -> Dec {
        let v = v.abs();
        if v == 0.0 || !v.is_finite() {
            return Dec { digits: Vec::new(), exp: 0 };
        }
        let s = format!("{v:.14e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let e: i32 = e.parse().unwrap_or(0);
        let mut digits: Vec<u8> = m.bytes().filter(u8::is_ascii_digit).collect();
        while digits.last() == Some(&b'0') {
            digits.pop();
        }
        Dec { digits, exp: e + 1 }
    }

    /// Whether the number is zero.
    pub fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// Rounds half up to `n` significant digits (n ≥ 1).
    pub fn round_sig(&self, n: usize) -> Dec {
        if self.digits.len() <= n {
            return self.clone();
        }
        let mut d: Vec<u8> = self.digits[..n].to_vec();
        let mut exp = self.exp;
        if self.digits[n] >= b'5' && carry(&mut d) {
            d.insert(0, b'1');
            d.pop();
            exp += 1;
        }
        while d.last() == Some(&b'0') {
            d.pop();
        }
        Dec { digits: d, exp }
    }

    /// Rounds half up to `decimals` places and returns the integer digits (empty for zero)
    /// and exactly `decimals` fraction digits.
    pub fn fixed(&self, decimals: usize) -> (String, String) {
        let total = self.exp as i64 + decimals as i64;
        let mut kept: Vec<u8> = Vec::new();
        let mut int_len = self.exp as i64;
        if total < 0 {
            return (String::new(), "0".repeat(decimals));
        }
        for i in 0..total as usize {
            kept.push(*self.digits.get(i).unwrap_or(&b'0'));
        }
        if self.digits.get(total as usize).is_some_and(|&c| c >= b'5') && carry(&mut kept) {
            kept.insert(0, b'1');
            int_len += 1;
        }
        let kept = String::from_utf8(kept).unwrap_or_default();
        if int_len > 0 {
            let i = int_len as usize;
            let ip = kept[..i].trim_start_matches('0');
            (String::from(ip), String::from(&kept[i..]))
        } else {
            let mut fp = "0".repeat((-int_len) as usize);
            fp.push_str(&kept);
            (String::new(), fp)
        }
    }
}

/// `x.floor()` without `std` (exact for every double).
pub fn floor(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// `x.round()` without `std`: half away from zero.
pub fn round(x: f64) -> f64 {
    if x < 0.0 {
        return -round(-x);
    }
    let f = floor(x);
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// Adds one at the last digit; true if it carried out of the first.
fn carry(d: &mut [u8]) -> bool {
    for c in d.iter_mut().rev() {
        if *c == b'9' {
            *c = b'0';
        } else {
            *c += 1;
            return false;
        }
    }
    true
}

/// The General format for a column wide enough to hold the number: up to 15 significant
/// digits, written plainly from 0.0001 up to 15 integer digits (16 when the number is
/// exactly what its 15 significant digits say) and, down to 1E-09, when it takes at most
/// 16 decimals; otherwise as `1.23456789012346E+16`. (Excel narrows General to the column: a default-width column
/// shows 11 characters, `1.23457E+11`; LibreOffice's General is the rule above.)
pub fn general(v: f64) -> String {
    if v.is_nan() {
        return String::from("#NUM!");
    }
    if v.is_infinite() {
        return String::from("#NUM!");
    }
    let d = Dec::of(v);
    if d.is_zero() {
        return String::from("0");
    }
    let sign = if v < 0.0 { "-" } else { "" };
    let e = d.exp - 1;
    let digits = core::str::from_utf8(&d.digits).unwrap_or("0");
    let decimals = d.digits.len() as i32 - d.exp;
    let plain = (-4..15).contains(&e) || ((-9..-4).contains(&e) && decimals <= 16) || (e == 15 && exact(&d, v.abs()));
    if plain {
        let decimals = (d.digits.len() as i64 - d.exp as i64).max(0) as usize;
        let (ip, fp) = d.fixed(decimals);
        let ip = if ip.is_empty() { "0" } else { ip.as_str() };
        if fp.is_empty() { format!("{sign}{ip}") } else { format!("{sign}{ip}.{fp}") }
    } else {
        let (first, rest) = digits.split_at(1);
        let es = if e < 0 { '-' } else { '+' };
        let ea = e.unsigned_abs();
        if rest.is_empty() { format!("{sign}{first}E{es}{ea:02}") } else { format!("{sign}{first}.{rest}E{es}{ea:02}") }
    }
}

fn exact(d: &Dec, v: f64) -> bool {
    let mut s = String::from_utf8(d.digits.clone()).unwrap_or_default();
    s.push_str(&format!("e{}", d.exp - d.digits.len() as i32));
    s.parse::<f64>().is_ok_and(|x| x == v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits() {
        assert_eq!(Dec::of(2.675).fixed(2), ("2".into(), "68".into()));
        assert_eq!(Dec::of(0.005).fixed(2), ("".into(), "01".into()));
        assert_eq!(Dec::of(0.004).fixed(2), ("".into(), "00".into()));
        assert_eq!(Dec::of(0.0004).fixed(2), ("".into(), "00".into()));
        assert_eq!(Dec::of(9.995).fixed(2), ("10".into(), "00".into()));
        assert_eq!(Dec::of(0.995).fixed(2), ("1".into(), "00".into()));
        assert_eq!(Dec::of(0.0995).fixed(1), ("".into(), "1".into()));
        assert_eq!(Dec::of(0.05).fixed(0), ("".into(), "".into()));
        assert_eq!(Dec::of(0.5).fixed(0), ("1".into(), "".into()));
        assert_eq!(Dec::of(1234.5).fixed(0), ("1235".into(), "".into()));
        assert_eq!(Dec::of(1e20).fixed(0), ("100000000000000000000".into(), "".into()));
        assert_eq!(Dec::of(0.1 + 0.2).fixed(17), ("".into(), "30000000000000000".into()));
        assert_eq!(Dec::of(99.96).round_sig(3), Dec { digits: b"1".to_vec(), exp: 3 });
    }

    #[test]
    fn floor_round() {
        for x in [
            0.0,
            0.5,
            1.5,
            2.5,
            -0.5,
            -1.5,
            0.499_999_999_999_999_94,
            1e300,
            -1e300,
            4_503_599_627_370_497.0,
            -2.000_001,
            7.999_999,
        ] {
            assert_eq!(floor(x), x.floor(), "{x}");
            assert_eq!(round(x), x.round(), "{x}");
        }
    }

    #[test]
    fn general_format() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"),
            (0.1 + 0.2, "0.3"),
            (1.0 / 3.0, "0.333333333333333"),
            (123456789012.0, "123456789012"),
            (1234567890123456.0, "1.23456789012346E+15"),
            (1234567890123450.0, "1234567890123450"),
            (1e15, "1000000000000000"),
            (1e16, "1E+16"),
            (1e-9, "0.000000001"),
            (9.99e-10, "9.99E-10"),
            (-0.5, "-0.5"),
            (123_456.789_012_345_7, "123456.789012346"),
            (1e100, "1E+100"),
            (5e-324, "4.94065645841247E-324"),
            (1.23456e-7, "0.000000123456"),
            (9.35861083160615e-6, "9.35861083160615E-06"),
            (0.000123456789012345, "0.000123456789012345"),
            (1.23456789012e-5, "0.0000123456789012"),
            (1.234567890123e-5, "1.234567890123E-05"),
            (1.234567891e-8, "1.234567891E-08"),
            (1.2345e-9, "0.0000000012345"),
            (0.123456789012346, "0.123456789012346"),
            (100000000000.5, "100000000000.5"),
            (8001011234567.0, "8001011234567"),
        ];
        for &(v, s) in cases {
            assert_eq!(general(v), s, "{v:e}");
        }
    }
}
