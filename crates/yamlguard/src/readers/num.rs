//! Number helpers shared by the reader models: exact radix conversion,
//! integer range checks on decimal strings, and the float-to-text rules of
//! JavaScript and Go.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Decimal digits of `digits` (ASCII digits of `radix`, at least one) without
/// leading zeros. Exact for any length.
pub(crate) fn radix_to_decimal(digits: &str, radix: u32) -> String {
    let mut limbs: Vec<u32> = Vec::new(); // little-endian base 10^9
    for c in digits.chars() {
        let mut carry = c.to_digit(radix).expect("digit of radix") as u64;
        for l in limbs.iter_mut() {
            let v = *l as u64 * radix as u64 + carry;
            *l = (v % 1_000_000_000) as u32;
            carry = v / 1_000_000_000;
        }
        while carry > 0 {
            limbs.push((carry % 1_000_000_000) as u32);
            carry /= 1_000_000_000;
        }
    }
    if limbs.is_empty() {
        return String::from("0");
    }
    let mut s = format!("{}", limbs[limbs.len() - 1]);
    for l in limbs.iter().rev().skip(1) {
        s.push_str(&format!("{l:09}"));
    }
    s
}

/// `digits` (decimal, no sign) without leading zeros ("0" if all zeros).
pub(crate) fn trim_zeros(digits: &str) -> &str {
    let t = digits.trim_start_matches('0');
    if t.is_empty() { "0" } else { t }
}

/// Compare two decimal magnitudes without leading zeros.
pub(crate) fn cmp_mag(a: &str, b: &str) -> core::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

pub(crate) const I64_MAX: &str = "9223372036854775807";
pub(crate) const I64_MIN_MAG: &str = "9223372036854775808";
pub(crate) const U64_MAX: &str = "18446744073709551615";

/// Whether `-`? `mag` fits a signed integer whose limits are `max` and
/// `min_mag`.
pub(crate) fn fits_signed(neg: bool, mag: &str, max: &str, min_mag: &str) -> bool {
    let mag = trim_zeros(mag);
    if neg { cmp_mag(mag, min_mag) != core::cmp::Ordering::Greater } else { cmp_mag(mag, max) != core::cmp::Ordering::Greater }
}

/// The signed decimal text of a magnitude.
pub(crate) fn signed(neg: bool, mag: &str) -> String {
    let mag = trim_zeros(mag);
    if neg && mag != "0" { format!("-{mag}") } else { String::from(mag) }
}

/// Nearest double to a decimal integer text (sign allowed).
pub(crate) fn decimal_to_f64(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or(f64::NAN)
}

/// Shortest round-trip digits and decimal exponent of a finite, non-zero
/// double: `1.5e-7` gives ("15", -7), meaning 1.5 x 10^-7.
pub(crate) fn shortest(x: f64) -> (String, i32) {
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').expect("exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    (digits, exp.parse().expect("exponent digits"))
}

fn shortest_f32(x: f32) -> (String, i32) {
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').expect("exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    (digits, exp.parse().expect("exponent digits"))
}

/// JavaScript `String(x)` (Number::toString, ECMA-262 6.1.6.1.20).
pub(crate) fn js_number_to_string(x: f64) -> String {
    if x.is_nan() {
        return String::from("NaN");
    }
    if x == 0.0 {
        return String::from("0");
    }
    if x.is_infinite() {
        return String::from(if x > 0.0 { "Infinity" } else { "-Infinity" });
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let (d, e) = shortest(x);
    let k = d.len() as i32;
    let n = e + 1; // the decimal point is after n digits
    let body = if k <= n && n <= 21 {
        let mut s = d.clone();
        for _ in 0..(n - k) {
            s.push('0');
        }
        s
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &d[..n as usize], &d[n as usize..])
    } else if -6 < n && n <= 0 {
        let mut s = String::from("0.");
        for _ in 0..(-n) {
            s.push('0');
        }
        s.push_str(&d);
        s
    } else {
        let exp = n - 1;
        let es = if exp >= 0 { format!("+{exp}") } else { format!("{exp}") };
        if k == 1 { format!("{d}e{es}") } else { format!("{}.{}e{es}", &d[..1], &d[1..]) }
    };
    format!("{sign}{body}")
}

/// Go `strconv.FormatFloat(x, 'g', -1, 32)`: the float32 nearest `x` in its
/// shortest digits, `%e` form when the exponent is below -4 or at least 6
/// (strconv/ftoa.go uses precision 6 for that choice in shortest mode).
pub(crate) fn go_format_g32(x: f64) -> String {
    let f = x as f32;
    if f.is_nan() {
        return String::from("NaN");
    }
    if f.is_infinite() {
        return String::from(if f > 0.0 { "+Inf" } else { "-Inf" });
    }
    if f == 0.0 {
        return String::from(if f.is_sign_negative() { "-0" } else { "0" });
    }
    let (d, exp) = shortest_f32(f);
    let nd = d.len() as i32;
    let sign = if f < 0.0 { "-" } else { "" };
    if exp < -4 || exp >= 6 {
        let mant = if nd == 1 { d.clone() } else { format!("{}.{}", &d[..1], &d[1..]) };
        let es = if exp < 0 { format!("-{:02}", -exp) } else { format!("+{exp:02}") };
        return format!("{sign}{mant}e{es}");
    }
    let dp = exp + 1;
    let body = if dp <= 0 {
        let mut s = String::from("0.");
        for _ in 0..(-dp) {
            s.push('0');
        }
        s.push_str(&d);
        s
    } else if dp >= nd {
        let mut s = d.clone();
        for _ in 0..(dp - nd) {
            s.push('0');
        }
        s
    } else {
        format!("{}.{}", &d[..dp as usize], &d[dp as usize..])
    };
    format!("{sign}{body}")
}

/// A double as people read it (`1.1`, `1000.0`, `inf`, `nan`, `1e+300`).
pub(crate) fn display_f64(x: f64) -> String {
    if x.is_nan() {
        return String::from("nan");
    }
    if x.is_infinite() {
        return String::from(if x > 0.0 { "inf" } else { "-inf" });
    }
    let s = format!("{x:?}");
    s
}

/// `f64::floor` without std (exact: below 2^52 a double's integer part
/// fits an i64, above it the double is already an integer).
pub(crate) fn floor(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4503599627370496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// The double holds an integer.
pub(crate) fn is_integral(x: f64) -> bool {
    x.is_finite() && floor(x) == x
}
