//! The few JavaScript semantics es-hangul's answers depend on.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// `/\s/` in JavaScript: ASCII whitespace, NBSP, U+1680, U+2000..=U+200A, the line and paragraph
/// separators, U+202F, U+205F, U+3000 and the BOM. (Rust's `char::is_whitespace` differs: it has
/// U+0085 and lacks U+FEFF.)
#[inline]
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// `/^\s$/.test(s)`: exactly one whitespace character.
pub fn is_blank(s: &str) -> bool {
    let mut it = s.chars();
    matches!((it.next(), it.next()), (Some(c), None) if is_space(c))
}

/// `Number.isInteger(x)`.
pub fn is_integer(x: f64) -> bool {
    x.is_finite() && x == trunc(x)
}

/// `Math.trunc` without std.
pub fn trunc(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if t == 0.0 && x.is_sign_negative() { -0.0 } else { t }
}

fn sci(s: &str) -> (String, i32) {
    let (mant, exp) = s.split_once('e').unwrap_or((s, "0"));
    (mant.chars().filter(|c| *c != '.').collect(), exp.parse().unwrap_or(0))
}

/// The shortest digits that round-trip to `x` (> 0, finite) and the decimal exponent of the
/// first digit. Rust's `{:e}` gives the shortest digits; when two candidates of that length are
/// equally close to `x`, ECMA-262 takes the even one, which Rust does not always do
/// (`1851300918497145.25` is `…145.2` in JavaScript, `…145.3` from `{:e}`).
pub fn shortest_digits(x: f64) -> (String, i32) {
    let (mut digits, exp) = sci(&format!("{x:e}"));
    let k = digits.len();
    if k >= 15 {
        // A tie needs x's exact expansion to be k + 1 digits ending in 5.
        let (exact, eexp) = sci(&format!("{x:.800e}"));
        let exact = exact.trim_end_matches('0');
        if eexp == exp && exact.len() == k + 1 && exact.ends_with('5') {
            let lower = &exact[..k];
            let mut upper: Vec<u8> = lower.bytes().collect();
            let mut i = upper.len();
            let mut carry = true;
            while carry && i > 0 {
                i -= 1;
                if upper[i] == b'9' {
                    upper[i] = b'0';
                } else {
                    upper[i] += 1;
                    carry = false;
                }
            }
            if !carry {
                let upper = String::from_utf8(upper).unwrap_or_default();
                let even = if (lower.as_bytes()[k - 1] - b'0') % 2 == 0 { String::from(lower) } else { upper };
                let back: Option<f64> = format!("{}.{}e{}", &even[..1], &even[1..], exp).parse().ok();
                if even != digits && back == Some(x) {
                    digits = even;
                }
            }
        }
    }
    (digits, exp)
}

/// `Number.prototype.toString()` (radix 10) as ECMA-262 `Number::toString` defines it: the
/// shortest digits that round-trip, laid out without an exponent when the decimal exponent `n`
/// satisfies `-6 < n <= 21`, else as `d.ddde±n`.
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return String::from("NaN");
    }
    if x == 0.0 {
        return String::from("0");
    }
    if x < 0.0 {
        let mut s = String::from("-");
        s.push_str(&number_to_string(-x));
        return s;
    }
    if x.is_infinite() {
        return String::from("Infinity");
    }
    let (digits, exp) = shortest_digits(x);
    let k = digits.len() as i32;
    let n = exp + 1;
    let mut out = String::new();
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n - 1 < 0 { '-' } else { '+' });
        out.push_str(&format!("{}", (n - 1).abs()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // The last two literals are exact doubles halfway between two shortest spellings (ties).
    #[allow(clippy::excessive_precision)]
    fn to_string() {
        for (x, s) in [
            (1.0, "1"),
            (0.5, "0.5"),
            (123456.789, "123456.789"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1.5e-7, "1.5e-7"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (-2.5, "-2.5"),
            (0.1 + 0.2, "0.30000000000000004"),
            (9007199254740993.0, "9007199254740992"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (5e-324, "5e-324"),
            (1851300918497145.25, "1851300918497145.2"),
            (1125899906842624.75, "1125899906842624.8"),
        ] {
            assert_eq!(number_to_string(x), s, "{x}");
        }
    }
}
