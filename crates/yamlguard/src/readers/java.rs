//! SnakeYAML 2.7 (`new Yaml().load`): the implicit resolvers of
//! resolver/Resolver.java (YAML 1.1 without `y`/`n`) and the constructors of
//! constructor/SafeConstructor.java, with Java's number parsing and the
//! lenient `java.util.Calendar` behind timestamps.

use alloc::string::String;
use alloc::vec::Vec;

use super::civil;
use super::num;
use super::pat::{Cur, bin, dig, dig_, hex, oct, whole};
use super::{Refusal, Value};

/// A tag SnakeYAML resolves a plain scalar to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tag {
    Bool,
    Int,
    Float,
    Merge,
    Null,
    Timestamp,
    Str,
}

fn bool_word(s: &str) -> bool {
    matches!(
        s,
        "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF"
    )
}

fn sexa(c: &mut Cur) -> bool {
    c.sexa_groups()
}

/// `^(?:[-+]?0b_*[0-1][0-1_]* | [-+]?0_*[0-7][0-7_]* | [-+]?(?:0|[1-9][0-9_]*)
/// | [-+]?0x_*[0-9a-fA-F][0-9a-fA-F_]* | [-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+)$`
pub(super) fn int_pattern(s: &str) -> bool {
    let prefixed = |p: u8, ok: fn(u8) -> bool| {
        whole(s, |c| {
            c.sign();
            c.eat(b'0')
                && c.eat(p)
                && {
                    c.eat_while(|x| x == b'_');
                    c.eat_if(ok)
                }
                && {
                    c.eat_while(|x| ok(x) || x == b'_');
                    true
                }
        })
    };
    prefixed(b'b', bin)
        || whole(s, |c| {
            c.sign();
            c.eat(b'0')
                && {
                    c.eat_while(|x| x == b'_');
                    c.eat_if(oct)
                }
                && {
                    c.eat_while(|x| oct(x) || x == b'_');
                    true
                }
        })
        || whole(s, |c| {
            c.sign();
            c.eat(b'0')
                || (c.eat_if(|x| (b'1'..=b'9').contains(&x)) && {
                    c.eat_while(dig_);
                    true
                })
        })
        || prefixed(b'x', hex)
        || whole(s, |c| {
            c.sign();
            c.eat_if(|x| (b'1'..=b'9').contains(&x)) && {
                c.eat_while(dig_);
                sexa(c)
            }
        })
}

fn exponent(c: &mut Cur) -> bool {
    let save = c.i;
    if (c.eat(b'e') || c.eat(b'E')) && {
        let _ = c.eat(b'-') || c.eat(b'+');
        c.eat_while(dig) > 0
    } {
        return true;
    }
    c.i = save;
    false
}

/// The FLOAT pattern of Resolver.java.
pub(super) fn float_pattern(s: &str) -> bool {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    if matches!(t, ".inf" | ".Inf" | ".INF") || matches!(s, ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    whole(s, |c| {
        c.sign();
        c.eat_if(dig)
            && {
                c.eat_while(dig_);
                c.eat(b'.')
            }
            && {
                c.eat_while(dig_);
                exponent(c);
                true
            }
    }) || whole(s, |c| {
        c.sign();
        c.eat_if(dig) && {
            c.eat_while(dig_);
            exponent(c)
        }
    }) || whole(s, |c| {
        c.sign();
        c.eat(b'.') && c.eat_while(dig_) > 0 && {
            exponent(c);
            true
        }
    }) || whole(s, |c| {
        c.sign();
        c.eat_if(dig)
            && {
                c.eat_while(dig_);
                sexa(c)
            }
            && c.eat(b'.')
            && {
                c.eat_while(dig_);
                true
            }
    })
}

/// The TIMESTAMP resolver pattern: `YYYY-MM-DD`, or a date with one- or
/// two-digit month and day followed by a time.
fn timestamp_pattern(s: &str) -> bool {
    match civil::parse_stamp(s, false) {
        Some(st) if st.hour.is_none() => st.month.len() == 2 && st.day.len() == 2,
        Some(_) => true,
        None => false,
    }
}

/// Resolver.resolve for a plain scalar (or one tagged `!`): the resolvers
/// registered for its first character, in order, with their length limits.
pub(super) fn resolve(s: &str) -> Tag {
    let n = s.encode_utf16().count();
    let Some(&first) = s.as_bytes().first() else {
        return Tag::Null;
    };
    let cands: &[(Tag, usize)] = match first {
        b'y' | b'Y' | b't' | b'T' | b'f' | b'F' | b'o' | b'O' => &[(Tag::Bool, 10)],
        b'n' | b'N' => &[(Tag::Bool, 10), (Tag::Null, 10)],
        b'-' | b'+' => &[(Tag::Int, 1024), (Tag::Float, 1024)],
        b'0'..=b'9' => &[(Tag::Int, 1024), (Tag::Float, 1024), (Tag::Timestamp, 50)],
        b'.' => &[(Tag::Float, 1024)],
        b'<' => &[(Tag::Merge, 10)],
        b'~' => &[(Tag::Null, 10)],
        _ => &[],
    };
    for &(t, limit) in cands {
        if n > limit {
            continue;
        }
        let hit = match t {
            Tag::Bool => bool_word(s),
            Tag::Int => int_pattern(s),
            Tag::Float => float_pattern(s),
            Tag::Merge => s == "<<",
            Tag::Null => matches!(s, "~" | "null" | "Null" | "NULL" | " "),
            Tag::Timestamp => timestamp_pattern(s),
            Tag::Str => false,
        };
        if hit {
            return t;
        }
    }
    Tag::Str
}

/// Digits of `radix` with an optional sign (Integer/Long/BigInteger.valueOf).
fn java_digits(s: &str, radix: u32) -> Option<(bool, String)> {
    let (neg, d) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if d.is_empty() || !d.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    Some((neg, num::radix_to_decimal(d, radix)))
}

/// Long.parseLong.
fn parse_long(s: &str) -> Option<i64> {
    let (neg, mag) = java_digits(s, 10)?;
    if !num::fits_signed(neg, &mag, num::I64_MAX, num::I64_MIN_MAG) {
        return None;
    }
    let v: i128 = mag.parse().ok()?;
    Some(if neg { -v } else { v } as i64)
}

/// createNumber: Integer, Long or BigInteger of the (signed) digits.
fn create_number(neg: bool, number: &str, radix: u32) -> Result<Value, Refusal> {
    let mut text = String::new();
    if neg {
        text.push('-');
    }
    text.push_str(number);
    let (n, mag) = java_digits(&text, radix).ok_or(Refusal::BadValue)?;
    Ok(Value::Int(num::signed(n, &mag)))
}

/// ConstructYamlInt.
pub(super) fn construct_int(raw: &str) -> Result<Value, Refusal> {
    let v: String = raw.chars().filter(|&c| c != '_').collect();
    if v.is_empty() {
        return Err(Refusal::BadValue);
    }
    let (neg, value) = match v.as_bytes()[0] {
        b'-' => (true, &v[1..]),
        b'+' => (false, &v[1..]),
        _ => (false, &v[..]),
    };
    if value == "0" {
        return Ok(Value::Int(String::from("0")));
    }
    if let Some(d) = value.strip_prefix("0b") {
        return create_number(neg, d, 2);
    }
    if let Some(d) = value.strip_prefix("0x") {
        return create_number(neg, d, 16);
    }
    if let Some(d) = value.strip_prefix('0') {
        return create_number(neg, d, 8);
    }
    if value.contains(':') {
        // int val, int bes, long parts: Java's wrapping arithmetic
        let mut parts: Vec<&str> = value.split(':').collect();
        while parts.last() == Some(&"") {
            parts.pop();
        }
        let mut bes: i32 = 1;
        let mut val: i32 = 0;
        for d in parts.iter().rev() {
            let p = parse_long(d).ok_or(Refusal::BadValue)?;
            val = (val as i64).wrapping_add(p.wrapping_mul(bes as i64)) as i32;
            bes = bes.wrapping_mul(60);
        }
        let s = alloc::format!("{val}");
        return create_number(neg, &s, 10);
    }
    create_number(neg, value, 10)
}

/// Double.valueOf / Double.parseDouble (decimal forms; a trailing
/// `f`/`F`/`d`/`D` type suffix is allowed, as in Java).
pub(super) fn parse_double(s: &str) -> Option<f64> {
    let t = s.trim_matches(|c: char| c <= ' ');
    let body = t.strip_prefix(['-', '+']).unwrap_or(t);
    let neg = t.starts_with('-');
    if body == "NaN" {
        return Some(f64::NAN);
    }
    if body == "Infinity" {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    let body = body.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(body);
    let ok = {
        let mut c = Cur::new(body);
        let a = c.eat_while(dig);
        let mut b = 0;
        if c.eat(b'.') {
            b = c.eat_while(dig);
        }
        (a > 0 || b > 0) && {
            if (c.eat(b'e') || c.eat(b'E')) && {
                let _ = c.eat(b'-') || c.eat(b'+');
                c.eat_while(dig) == 0
            } {
                return None;
            }
            c.end()
        }
    };
    if !ok {
        return None;
    }
    let mut text = String::new();
    if neg {
        text.push('-');
    }
    text.push_str(body);
    text.parse::<f64>().ok()
}

/// ConstructYamlFloat.
pub(super) fn construct_float(raw: &str) -> Result<Value, Refusal> {
    let v: String = raw.chars().filter(|&c| c != '_').collect();
    if v.is_empty() {
        return Err(Refusal::BadValue);
    }
    let (sign, value) = match v.as_bytes()[0] {
        b'-' => (-1.0, &v[1..]),
        b'+' => (1.0, &v[1..]),
        _ => (1.0, &v[..]),
    };
    let lower = value.to_ascii_lowercase();
    if lower == ".inf" {
        return Ok(Value::Float(if sign < 0.0 { f64::NEG_INFINITY } else { f64::INFINITY }));
    }
    if lower == ".nan" {
        return Ok(Value::Float(f64::NAN));
    }
    if value.contains(':') {
        let mut parts: Vec<&str> = value.split(':').collect();
        while parts.last() == Some(&"") {
            parts.pop();
        }
        let mut bes: i32 = 1;
        let mut val = 0.0f64;
        for d in parts.iter().rev() {
            val += parse_double(d).ok_or(Refusal::BadValue)? * bes as f64;
            bes = bes.wrapping_mul(60);
        }
        return Ok(Value::Float(sign * val));
    }
    let d = parse_double(value).ok_or(Refusal::BadValue)?;
    Ok(Value::Float(d * sign))
}

/// Math.round for the non-negative values it gets here: half up.
fn java_round(x: f64) -> i64 {
    let f = super::num::floor(x);
    if x - f >= 0.5 { f as i64 + 1 } else { f as i64 }
}

/// The offset of `TimeZone.getTimeZone("GMT" + h + (":" + m | "00"))`, in
/// minutes: Java's custom-ID rules, GMT (0) when the ID is invalid.
fn custom_zone(h: &str, m: Option<&str>) -> i64 {
    let (neg, digits) = (h.starts_with('-'), &h[1..]);
    let (hours, mins) = match m {
        Some(m) => (civil::num(digits) as i64, civil::num(m) as i64),
        None => {
            // "GMT+h00" / "GMT+hh00": 3 or 4 digits are hhmm
            let mut all = String::from(digits);
            all.push_str("00");
            let n = civil::num(&all) as i64;
            if all.len() <= 2 { (n, 0) } else { (n / 100, n % 100) }
        }
    };
    if hours > 23 || mins > 59 {
        return 0;
    }
    let off = hours * 60 + mins;
    if neg { -off } else { off }
}

/// ConstructYamlTimestamp: a `java.util.Date` (milliseconds) from a lenient
/// Calendar, so out-of-range fields roll over (February 30 is March 2).
pub(super) fn construct_timestamp(raw: &str) -> Result<Value, Refusal> {
    let st = civil::parse_stamp(raw, true).ok_or(Refusal::BadValue)?;
    let year = civil::num(st.year) as i64;
    let month = civil::num(st.month) as i64;
    let day = civil::num(st.day) as i64;
    // lenient: months roll into years, days and times add up
    let m0 = month - 1;
    let y = year + m0.div_euclid(12);
    let m = (m0.rem_euclid(12) + 1) as u32;
    let base_days = civil::days_from_civil(y, m, 1) + (day - 1);
    let mut millis: i128 = base_days as i128 * 86_400_000;
    if let Some(hour) = st.hour {
        let mut sec_text = String::from(st.second);
        if let Some(f) = st.fraction {
            sec_text.push('.');
            sec_text.push_str(f);
        }
        let fractions = parse_double(&sec_text).ok_or(Refusal::BadValue)?;
        let sec = super::num::floor(fractions);
        let ms = java_round((fractions - sec) * 1000.0);
        let off_min = match st.tz {
            Some((sign, h, m)) => {
                let mut hs = String::new();
                hs.push(sign);
                hs.push_str(h);
                custom_zone(&hs, m)
            }
            None => 0,
        };
        millis += (civil::num(hour) as i128 * 3600 + civil::num(st.minute) as i128 * 60 + sec as i128) * 1000 + ms as i128;
        millis -= off_min as i128 * 60_000;
    }
    let (days, nanos) = civil::from_nanos(millis * 1_000_000);
    Ok(Value::Time { days, nanos })
}

/// Base64 (the standard alphabet) with whitespace ignored. With
/// `require_padding` the length must be a multiple of four; without, a
/// missing final `=` is accepted (java.util.Base64's basic decoder).
pub(crate) fn base64_decode(s: &str, require_padding: bool) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::new();
    let mut pad = 0;
    for c in s.bytes() {
        if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            continue;
        }
        if c == b'=' {
            pad += 1;
            continue;
        }
        if pad > 0 {
            return None;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        vals.push(v);
    }
    let rem = vals.len() % 4;
    if rem == 1 || pad > 2 {
        return None;
    }
    if pad > 0 && (vals.len() + pad) % 4 != 0 {
        return None;
    }
    if require_padding && pad == 0 && rem != 0 {
        return None;
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        let mut acc: u32 = 0;
        for (i, v) in chunk.iter().enumerate() {
            acc |= (*v as u32) << (18 - 6 * i);
        }
        let n = chunk.len() * 6 / 8;
        for i in 0..n {
            out.push((acc >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

/// The value of a scalar with its tag (`None` for a tag SnakeYAML has no
/// constructor for).
pub(super) fn construct(tag: Tag, raw: &str) -> Result<Value, Refusal> {
    match tag {
        Tag::Null => Ok(Value::Null),
        Tag::Bool => Ok(match raw.to_lowercase().as_str() {
            "yes" | "true" | "on" => Value::Bool(true),
            "no" | "false" | "off" => Value::Bool(false),
            _ => Value::Null,
        }),
        Tag::Int => construct_int(raw),
        Tag::Float => construct_float(raw),
        Tag::Timestamp => construct_timestamp(raw),
        Tag::Str => Ok(Value::Str(String::from(raw))),
        Tag::Merge => Err(Refusal::Constructor),
    }
}

/// The constructor for an explicit tag.
pub(super) fn explicit(tag: &str, raw: &str) -> Result<Value, Refusal> {
    match tag.strip_prefix("tag:yaml.org,2002:") {
        Some("null") => construct(Tag::Null, raw),
        Some("bool") => construct(Tag::Bool, raw),
        Some("int") => construct(Tag::Int, raw),
        Some("float") => construct(Tag::Float, raw),
        Some("timestamp") => construct(Tag::Timestamp, raw),
        Some("str") => construct(Tag::Str, raw),
        Some("binary") => {
            let clean: String = raw.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}')).collect();
            base64_decode(&clean, false).map(Value::Binary).ok_or(Refusal::BadValue)
        }
        _ => Err(Refusal::Constructor),
    }
}

/// `Object.equals` (and hashCode) between keys: classes must match (an
/// Integer is never a Double), doubles compare by bits (NaN equals NaN, 0.0
/// is not -0.0).
pub(super) fn key_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits(),
        (Value::Seq(x), Value::Seq(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| key_eq(p, q)),
        (Value::Map(x), Value::Map(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| key_eq(k, k2) && key_eq(v, v2))),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(int_pattern("0b_1"));
        assert!(int_pattern("0_7"));
        assert!(!int_pattern("09"));
        assert!(int_pattern("1:30"));
        assert!(!int_pattern("0:30"));
        assert!(float_pattern("._"));
        assert!(float_pattern("1e3"));
        assert_eq!(resolve("y"), Tag::Str);
        assert_eq!(resolve("NO"), Tag::Bool);
        assert_eq!(resolve(""), Tag::Null);
        assert_eq!(resolve("2001-12-14"), Tag::Timestamp);
        assert_eq!(resolve("2001-1-2"), Tag::Str);
    }

    #[test]
    fn numbers() {
        assert_eq!(construct_int("010"), Ok(Value::Int(String::from("8"))));
        assert_eq!(construct_int("190:20:30"), Ok(Value::Int(String::from("685230"))));
        assert_eq!(construct_float("._"), Err(Refusal::BadValue));
        assert_eq!(construct_float("1:30.5"), Ok(Value::Float(90.5)));
    }
}
