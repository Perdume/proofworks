//! The JavaScript readers: js-yaml 4.1.1 and 4.3.3 (lib/type/*.js, default
//! schema), js-yaml 5.5.1 (CORE_SCHEMA), eemeli/yaml 2.9.1 (core schema, and
//! the YAML 1.1 schema under a `%YAML 1.1` directive), and the JavaScript
//! value rules they share: numbers are doubles, object keys are strings.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::civil;
use super::num;
use super::pat::{Cur, dig, hex, oct, whole};
use super::{Refusal, Value};

/// Which JavaScript reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Js {
    V41,
    V43,
    V5,
    /// eemeli/yaml (and the Actions parser on top of it), YAML 1.2 core.
    Eemeli,
    /// eemeli/yaml under `%YAML 1.1`.
    Eemeli11,
}

/// A resolved implicit tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tag {
    Null,
    Bool,
    Int,
    Float,
    Timestamp,
    Merge,
    Str,
}

/// `parseInt(digits, radix)` for digits of the radix: the nearest double.
fn parse_int(digits: &str, radix: u32) -> f64 {
    num::decimal_to_f64(&num::radix_to_decimal(digits, radix))
}

fn js_parse_float(s: &str) -> f64 {
    // JavaScript parseFloat on text the patterns validated: sign, digits,
    // optional fraction, optional exponent.
    let t = s.strip_suffix('.').unwrap_or(s);
    let fixed = t.replacen(".e", "e", 1).replacen(".E", "E", 1);
    fixed.parse::<f64>().unwrap_or(f64::NAN)
}

// ---- js-yaml 4 ----

fn int41(data: &str) -> bool {
    let b = data.as_bytes();
    let max = b.len();
    if max == 0 {
        return false;
    }
    let mut index = 0;
    let mut ch = b[0];
    if ch == b'-' || ch == b'+' {
        index += 1;
        ch = *b.get(index).unwrap_or(&0);
    }
    let mut has_digits = false;
    if ch == b'0' {
        if index + 1 == max {
            return true;
        }
        index += 1;
        ch = b[index];
        let prefixed = |ok: fn(u8) -> bool, start: usize| -> bool {
            let mut has = false;
            let mut last = 0u8;
            for &c in &b[start..] {
                last = c;
                if c == b'_' {
                    continue;
                }
                if !ok(c) {
                    return false;
                }
                has = true;
            }
            has && last != b'_'
        };
        match ch {
            b'b' => return prefixed(|c| c == b'0' || c == b'1', index + 1),
            b'x' => return prefixed(hex, index + 1),
            b'o' => return prefixed(oct, index + 1),
            _ => {}
        }
    }
    if ch == b'_' {
        return false;
    }
    let mut last = 0u8;
    for &c in &b[index..] {
        last = c;
        if c == b'_' {
            continue;
        }
        if !c.is_ascii_digit() {
            return false;
        }
        has_digits = true;
    }
    has_digits && last != b'_'
}

fn int43(data: &str) -> bool {
    let b = data.as_bytes();
    let max = b.len();
    if max == 0 {
        return false;
    }
    let mut index = 0;
    let mut ch = b[0];
    if ch == b'-' || ch == b'+' {
        index += 1;
        ch = *b.get(index).unwrap_or(&0);
    }
    if ch == b'0' {
        if index + 1 == max {
            return true;
        }
        index += 1;
        ch = b[index];
        let prefixed = |ok: fn(u8) -> bool, start: usize| -> bool { start < max && b[start..].iter().all(|&c| ok(c)) };
        match ch {
            b'b' => return prefixed(|c| c == b'0' || c == b'1', index + 1),
            b'x' => return prefixed(hex, index + 1),
            b'o' => return prefixed(oct, index + 1),
            _ => {}
        }
    }
    index < max && b[index..].iter().all(u8::is_ascii_digit) && js4_int_value(data).is_finite()
}

/// constructYamlInteger (4.1 removes `_` first; 4.3 has none).
fn js4_int_value(data: &str) -> f64 {
    let value: String = data.chars().filter(|&c| c != '_').collect();
    let (sign, v) = match value.as_bytes().first() {
        Some(b'-') => (-1.0, &value[1..]),
        Some(b'+') => (1.0, &value[1..]),
        _ => (1.0, &value[..]),
    };
    if v == "0" {
        return 0.0;
    }
    let digits = |d: &str, r: u32| -> f64 {
        // parseInt stops at the first non-digit; the patterns allow none
        let n = d.chars().take_while(|c| c.is_digit(r)).count();
        if n == 0 { f64::NAN } else { parse_int(&d[..n], r) }
    };
    if let Some(d) = v.strip_prefix("0b") {
        return sign * digits(d, 2);
    }
    if let Some(d) = v.strip_prefix("0x") {
        return sign * digits(d, 16);
    }
    if let Some(d) = v.strip_prefix("0o") {
        return sign * digits(d, 8);
    }
    sign * digits(v, 10)
}

fn exponent(c: &mut Cur, sign_required: bool) -> bool {
    let save = c.i;
    if (c.eat(b'e') || c.eat(b'E')) && {
        let signed = c.eat(b'-') || c.eat(b'+');
        (signed || !sign_required) && c.eat_while(dig) > 0
    } {
        return true;
    }
    c.i = save;
    false
}

fn special(s: &str) -> bool {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    matches!(t, ".inf" | ".Inf" | ".INF") || matches!(s, ".nan" | ".NaN" | ".NAN")
}

/// The FLOAT pattern of js-yaml 4.1 (`under`: `_` allowed) or 4.3.
fn float4_pattern(s: &str, under: bool) -> bool {
    let d = |c: u8| c.is_ascii_digit() || (under && c == b'_');
    special(s)
        || whole(s, |c| {
            c.sign();
            c.eat_if(dig) && {
                c.eat_while(d);
                if c.eat(b'.') {
                    c.eat_while(d);
                }
                exponent(c, false);
                true
            }
        })
        || whole(s, |c| {
            c.eat(b'.') && c.eat_while(d) > 0 && {
                exponent(c, false);
                true
            }
        })
}

fn float_value(data: &str) -> f64 {
    let value = data.replace('_', "").to_ascii_lowercase();
    let (sign, v) = match value.as_bytes().first() {
        Some(b'-') => (-1.0, &value[1..]),
        Some(b'+') => (1.0, &value[1..]),
        _ => (1.0, &value[..]),
    };
    if v == ".inf" {
        return sign * f64::INFINITY;
    }
    if v == ".nan" {
        return f64::NAN;
    }
    sign * js_parse_float(v)
}

/// The timestamp resolver regexps of js-yaml 4.
fn timestamp4(s: &str) -> bool {
    match civil::parse_stamp(s, false) {
        Some(st) if st.hour.is_none() => st.month.len() == 2 && st.day.len() == 2,
        Some(_) => true,
        None => false,
    }
}

/// `Date.UTC` with its two-digit-year rule, in milliseconds.
fn date_utc(year: i64, month0: i64, day: i64, h: i64, m: i64, s: i64, ms: i64) -> i128 {
    let year = if (0..=99).contains(&year) { 1900 + year } else { year };
    let ym = year + month0.div_euclid(12);
    let mn = (month0.rem_euclid(12) + 1) as u32;
    let days = civil::days_from_civil(ym, mn, 1) as i128 + (day as i128 - 1);
    days * 86_400_000 + ((h as i128 * 60 + m as i128) * 60 + s as i128) * 1000 + ms as i128
}

fn ms_value(ms: i128) -> Value {
    let (days, nanos) = civil::from_nanos(ms * 1_000_000);
    Value::Time { days, nanos }
}

/// constructYamlTimestamp (js-yaml 4).
fn timestamp4_value(s: &str) -> Result<Value, Refusal> {
    let st = civil::parse_stamp(s, false).ok_or(Refusal::BadValue)?;
    let year = civil::num(st.year) as i64;
    let month0 = civil::num(st.month) as i64 - 1;
    let day = civil::num(st.day) as i64;
    let Some(hour) = st.hour else {
        return Ok(ms_value(date_utc(year, month0, day, 0, 0, 0, 0)));
    };
    let mut fraction = 0i64;
    if let Some(f) = st.fraction.filter(|f| !f.is_empty()) {
        let mut three: String = f.chars().take(3).collect();
        while three.len() < 3 {
            three.push('0');
        }
        fraction = civil::num(&three) as i64;
    }
    let mut ms = date_utc(year, month0, day, civil::num(hour) as i64, civil::num(st.minute) as i64, civil::num(st.second) as i64, fraction);
    if let Some((sign, h, m)) = st.tz {
        let delta = (civil::num(h) as i128 * 60 + m.map_or(0, |m| civil::num(m) as i128)) * 60_000;
        ms -= if sign == '-' { -delta } else { delta };
    }
    Ok(ms_value(ms))
}

/// resolveYamlBinary / constructYamlBinary (js-yaml 4).
fn binary4(s: &str) -> Option<Vec<u8>> {
    let mut bitlen = 0;
    for c in s.chars() {
        match c {
            '\n' | '\r' => {}
            'A'..='Z' | 'a'..='z' | '0'..='9' | '+' | '/' | '=' => bitlen += 6,
            _ => return None,
        }
    }
    if bitlen % 8 != 0 {
        return None;
    }
    // constructYamlBinary, step for step: every `=` is dropped, and an
    // empty input still dumps a full (zero) tail of three bytes.
    const MAP: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let input: Vec<u32> = s.bytes().filter(|c| !matches!(c, b'\r' | b'\n' | b'=')).map(|c| MAP.iter().position(|&m| m == c).unwrap() as u32).collect();
    let mut bits: u32 = 0;
    let mut out = Vec::new();
    for (idx, v) in input.iter().enumerate() {
        if idx % 4 == 0 && idx > 0 {
            out.extend_from_slice(&[(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
        }
        bits = (bits << 6) | v;
    }
    match input.len() % 4 {
        0 => out.extend_from_slice(&[(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]),
        3 => out.extend_from_slice(&[(bits >> 10) as u8, (bits >> 2) as u8]),
        2 => out.push((bits >> 4) as u8),
        _ => {}
    }
    Some(out)
}

/// Implicit resolution of a plain scalar by js-yaml 4 (`under`: 4.1).
pub(super) fn resolve4(js: Js, s: &str) -> Tag {
    let v41 = js == Js::V41;
    if matches!(s, "~" | "null" | "Null" | "NULL" | "") {
        return Tag::Null;
    }
    if matches!(s, "true" | "True" | "TRUE" | "false" | "False" | "FALSE") {
        return Tag::Bool;
    }
    if if v41 { int41(s) } else { int43(s) } {
        return Tag::Int;
    }
    let float_ok =
        if v41 { float4_pattern(s, true) && !s.ends_with('_') } else { float4_pattern(s, false) && (js_parse_float_prefix(s).is_finite() || special(s)) };
    if float_ok {
        return Tag::Float;
    }
    if timestamp4(s) {
        return Tag::Timestamp;
    }
    if s == "<<" {
        return Tag::Merge;
    }
    Tag::Str
}

/// JavaScript parseFloat of the whole text (sign allowed), NaN when it
/// starts with no number.
fn js_parse_float_prefix(s: &str) -> f64 {
    let (sign, t) = match s.as_bytes().first() {
        Some(b'-') => (-1.0, &s[1..]),
        Some(b'+') => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    if t.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    let mut c = Cur::new(t);
    let a = c.eat_while(dig);
    let mut b = 0;
    let save = c.i;
    if c.eat(b'.') {
        b = c.eat_while(dig);
        if b == 0 && a == 0 {
            c.i = save;
        }
    }
    if a == 0 && b == 0 {
        return f64::NAN;
    }
    exponent(&mut c, false);
    sign * js_parse_float(&t[..c.i])
}

/// The value of a scalar resolved (implicitly or by an explicit tag) to
/// `tag` in js-yaml 4.
pub(super) fn construct4(js: Js, tag: Tag, s: &str) -> Result<Value, Refusal> {
    Ok(match tag {
        Tag::Null => Value::Null,
        Tag::Bool => Value::Bool(matches!(s, "true" | "True" | "TRUE")),
        Tag::Int => Value::Num(js4_int_value(s)),
        Tag::Float => Value::Num(if js == Js::V41 { float_value(s) } else { float_value(s) }),
        Tag::Timestamp => timestamp4_value(s)?,
        Tag::Merge => Value::Str(String::from(s)),
        Tag::Str => Value::Str(String::from(s)),
    })
}

/// js-yaml 4 with an explicit tag (`!!int`, `!!binary`, ...).
pub(super) fn explicit4(js: Js, tag: &str, s: Option<&str>) -> Result<Value, Refusal> {
    let name = tag.strip_prefix("tag:yaml.org,2002:");
    let text = s.unwrap_or("");
    let ok = |t: Tag| -> Result<Value, Refusal> {
        let resolves = match t {
            Tag::Null => s.is_none() || matches!(text, "~" | "null" | "Null" | "NULL"),
            Tag::Bool => matches!(text, "true" | "True" | "TRUE" | "false" | "False" | "FALSE"),
            Tag::Int => {
                if js == Js::V41 {
                    int41(text)
                } else {
                    int43(text)
                }
            }
            Tag::Float => {
                if js == Js::V41 {
                    float4_pattern(text, true) && !text.ends_with('_')
                } else {
                    float4_pattern(text, false) && (js_parse_float_prefix(text).is_finite() || special(text))
                }
            }
            Tag::Timestamp => civil::parse_stamp(text, false).is_some_and(|st| st.hour.is_some() || (st.month.len() == 2 && st.day.len() == 2)),
            Tag::Merge => s.is_none() || text == "<<",
            Tag::Str => true,
        };
        if !resolves {
            return Err(Refusal::BadValue);
        }
        construct4(js, t, text)
    };
    match name {
        Some("null") => ok(Tag::Null),
        Some("bool") => ok(Tag::Bool),
        Some("int") => ok(Tag::Int),
        Some("float") => ok(Tag::Float),
        Some("timestamp") => ok(Tag::Timestamp),
        Some("str") => Ok(Value::Str(String::from(text))),
        Some("merge") => ok(Tag::Merge),
        Some("binary") => binary4(text).map(Value::Binary).ok_or(Refusal::BadValue),
        _ => Err(Refusal::Constructor),
    }
}

// ---- js-yaml 5 (CORE_SCHEMA) ----

fn int5(s: &str, explicit: bool) -> Option<f64> {
    let body_ok = |b: &str| -> bool {
        (b.strip_prefix("0o").is_some_and(|d| !d.is_empty() && d.bytes().all(oct)))
            || (b.strip_prefix("0x").is_some_and(|d| !d.is_empty() && d.bytes().all(hex)))
            || (!b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))
            || (explicit && b.strip_prefix("0b").is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c == b'0' || c == b'1')))
    };
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    let ok = if explicit || unsigned.len() == s.len() {
        body_ok(unsigned)
    } else {
        // implicit: a sign only on decimal digits
        !unsigned.is_empty() && unsigned.bytes().all(|c| c.is_ascii_digit())
    };
    if !ok {
        return None;
    }
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let v = if let Some(d) = unsigned.strip_prefix("0b") {
        parse_int(d, 2)
    } else if let Some(d) = unsigned.strip_prefix("0o") {
        parse_int(d, 8)
    } else if let Some(d) = unsigned.strip_prefix("0x") {
        parse_int(d, 16)
    } else {
        parse_int(unsigned, 10)
    };
    let r = sign * v;
    if r.is_finite() { Some(r) } else { None }
}

fn float5(s: &str) -> Option<f64> {
    let pat = special(s)
        || whole(s, |c| {
            c.sign();
            c.eat_while(dig) > 0 && {
                if c.eat(b'.') {
                    c.eat_while(dig);
                }
                exponent(c, false);
                true
            }
        })
        || whole(s, |c| {
            c.sign();
            c.eat(b'.') && c.eat_while(dig) > 0 && {
                exponent(c, false);
                true
            }
        });
    if !pat {
        return None;
    }
    let r = float_value(s);
    if r.is_finite() || special(s) { Some(r) } else { None }
}

/// js-yaml 5: a plain scalar under CORE_SCHEMA.
pub(super) fn resolve5(s: &str) -> Value {
    if matches!(s, "" | "~" | "null" | "Null" | "NULL") {
        return Value::Null;
    }
    match s {
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if let Some(n) = int5(s, false) {
        return Value::Num(n);
    }
    if let Some(f) = float5(s) {
        return Value::Num(f);
    }
    Value::Str(String::from(s))
}

/// js-yaml 5 with an explicit tag.
pub(super) fn explicit5(tag: &str, s: &str) -> Result<Value, Refusal> {
    match tag.strip_prefix("tag:yaml.org,2002:") {
        Some("str") => Ok(Value::Str(String::from(s))),
        Some("null") => {
            if matches!(s, "" | "~" | "null" | "Null" | "NULL") {
                Ok(Value::Null)
            } else {
                Err(Refusal::BadValue)
            }
        }
        Some("bool") => match s {
            "true" | "True" | "TRUE" => Ok(Value::Bool(true)),
            "false" | "False" | "FALSE" => Ok(Value::Bool(false)),
            _ => Err(Refusal::BadValue),
        },
        Some("int") => int5(s, true).map(Value::Num).ok_or(Refusal::BadValue),
        Some("float") => float5(s).map(Value::Num).ok_or(Refusal::BadValue),
        _ => Err(Refusal::Constructor),
    }
}

// ---- eemeli/yaml ----

/// A plain scalar under eemeli's core schema (or 1.1 schema).
pub(super) fn resolve_eemeli(js: Js, s: &str) -> Value {
    if js == Js::Eemeli11 {
        return resolve_eemeli11(s);
    }
    if matches!(s, "" | "~" | "null" | "Null" | "NULL") {
        return Value::Null;
    }
    match s {
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if let Some(d) = s.strip_prefix("0o").filter(|d| !d.is_empty() && d.bytes().all(oct)) {
        return Value::Num(parse_int(d, 8));
    }
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    if !unsigned.is_empty() && unsigned.bytes().all(|c| c.is_ascii_digit()) {
        let v = parse_int(unsigned, 10);
        return Value::Num(if s.starts_with('-') { -v } else { v });
    }
    if let Some(d) = s.strip_prefix("0x").filter(|d| !d.is_empty() && d.bytes().all(hex)) {
        return Value::Num(parse_int(d, 16));
    }
    if special(s) {
        let lower = s.to_ascii_lowercase();
        return Value::Num(if lower.ends_with("nan") {
            f64::NAN
        } else if s.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    // floatExp then float
    let mantissa = |c: &mut Cur| -> bool {
        c.sign();
        if c.eat(b'.') {
            c.eat_while(dig) > 0
        } else {
            c.eat_while(dig) > 0 && {
                if c.eat(b'.') {
                    c.eat_while(dig);
                }
                true
            }
        }
    };
    if whole(s, |c| mantissa(c) && exponent(c, false)) {
        return Value::Num(js_parse_float_prefix(s));
    }
    if whole(s, |c| {
        c.sign();
        if c.eat(b'.') {
            c.eat_while(dig) > 0
        } else {
            c.eat_while(dig) > 0 && c.eat(b'.') && {
                c.eat_while(dig);
                true
            }
        }
    }) {
        return Value::Num(js_parse_float_prefix(s));
    }
    Value::Str(String::from(s))
}

/// eemeli's YAML 1.1 schema (only reached under `%YAML 1.1`).
fn resolve_eemeli11(s: &str) -> Value {
    if matches!(s, "" | "~" | "null" | "Null" | "NULL") {
        return Value::Null;
    }
    if matches!(s, "Y" | "y" | "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON") {
        return Value::Bool(true);
    }
    if matches!(s, "N" | "n" | "no" | "No" | "NO" | "false" | "False" | "FALSE" | "off" | "Off" | "OFF") {
        return Value::Bool(false);
    }
    let neg = s.starts_with('-');
    let u = s.strip_prefix(['-', '+']).unwrap_or(s);
    let signed = |v: f64| Value::Num(if neg { -v } else { v });
    let clean = |d: &str| -> String { d.chars().filter(|&c| c != '_').collect() };
    if let Some(d) = u.strip_prefix("0b").filter(|d| !d.is_empty() && d.bytes().all(|c| c == b'0' || c == b'1' || c == b'_')) {
        let c = clean(d);
        return signed(if c.is_empty() { f64::NAN } else { parse_int(&c, 2) });
    }
    if u.len() > 1 && u.starts_with('0') && u[1..].bytes().all(|c| oct(c) || c == b'_') {
        let c = clean(&u[1..]);
        return signed(if c.is_empty() { f64::NAN } else { parse_int(&c, 8) });
    }
    if u.bytes().next().is_some_and(|c| c.is_ascii_digit()) && u.bytes().all(|c| c.is_ascii_digit() || c == b'_') {
        return signed(parse_int(&clean(u), 10));
    }
    Value::Str(String::from(s))
}

/// eemeli with an explicit tag: the schema's tags of that name whose test
/// matches, then the known 1.1 tags; anything else is a warning and the
/// text stays a string.
pub(super) fn explicit_eemeli(js: Js, tag: &str, s: &str) -> Value {
    let name = tag.strip_prefix("tag:yaml.org,2002:");
    match name {
        Some("str") => Value::Str(String::from(s)),
        Some("null") | Some("bool") | Some("int") | Some("float") => {
            let v = resolve_eemeli(js, s);
            let same = matches!((name, &v), (Some("null"), Value::Null) | (Some("bool"), Value::Bool(_)) | (Some("int") | Some("float"), Value::Num(_)));
            let kind_ok = match (name, &v) {
                (Some("int"), Value::Num(_)) => is_eemeli_int(js, s),
                (Some("float"), Value::Num(_)) => !is_eemeli_int(js, s),
                _ => true,
            };
            if same && kind_ok { v } else { Value::Str(String::from(s)) }
        }
        Some("timestamp") => eemeli_timestamp(s).unwrap_or_else(|| Value::Str(String::from(s))),
        Some("binary") => Value::Binary(super::b64::node(s.as_bytes())),
        _ => Value::Str(String::from(s)),
    }
}

fn is_eemeli_int(js: Js, s: &str) -> bool {
    let u = s.strip_prefix(['-', '+']).unwrap_or(s);
    if js == Js::Eemeli11 {
        return u.bytes().all(|c| c.is_ascii_hexdigit() || c == b'_' || c == b'x' || c == b'b');
    }
    s.strip_prefix("0o").is_some_and(|d| !d.is_empty() && d.bytes().all(oct))
        || (!u.is_empty() && u.bytes().all(|c| c.is_ascii_digit()))
        || s.strip_prefix("0x").is_some_and(|d| !d.is_empty() && d.bytes().all(hex))
}

/// The yaml-1.1 timestamp tag of eemeli (a known tag in the core schema).
fn eemeli_timestamp(s: &str) -> Option<Value> {
    let st = civil::parse_stamp(s, false)?;
    let year = civil::num(st.year) as i64;
    let month0 = civil::num(st.month) as i64 - 1;
    let day = civil::num(st.day) as i64;
    let Some(hour) = st.hour else {
        return Some(ms_value(date_utc(year, month0, day, 0, 0, 0, 0)));
    };
    let ms = match st.fraction {
        Some(f) if !f.is_empty() => {
            let mut t: String = f.chars().take(3).collect();
            while t.len() < 3 {
                t.push('0');
            }
            civil::num(&t) as i64
        }
        Some(_) => return None,
        None => 0,
    };
    let mut date = date_utc(year, month0, day, civil::num(hour) as i64, civil::num(st.minute) as i64, civil::num(st.second) as i64, ms);
    if let Some((sign, h, m)) = st.tz {
        let mut d = civil::num(h) as i64 * if m.is_some() { 60 } else { 1 } + m.map_or(0, |m| civil::num(m) as i64);
        if m.is_none() && d.abs() < 30 {
            d *= 60;
        }
        if sign == '-' {
            d = -d;
        }
        date -= 60_000 * d as i128;
    }
    Some(ms_value(date))
}

// ---- keys ----

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `Date.prototype.toString` in a UTC time zone (the recorded drivers run
/// with TZ unset).
fn date_to_string(days: i64, nanos: u64) -> String {
    let (y, m, d) = civil::civil_from_days(days);
    let secs = nanos / 1_000_000_000;
    let wd = DAYS[days.rem_euclid(7) as usize];
    let year = if y >= 0 { format!("{y:04}") } else { format!("-{:06}", -y) };
    format!("{wd} {} {d:02} {year} {:02}:{:02}:{:02} GMT+0000 (Coordinated Universal Time)", MONTHS[(m - 1) as usize], secs / 3600, secs / 60 % 60, secs % 60)
}

/// JavaScript `String(value)` for a mapping key (js-yaml 4 storeMappingPair:
/// arrays join their items, plain objects are "[object Object]").
pub(super) fn string_key4(v: &Value) -> Result<String, Refusal> {
    Ok(match v {
        Value::Seq(items) => {
            let mut parts = Vec::new();
            for x in items {
                parts.push(match x {
                    Value::Seq(_) => return Err(Refusal::UnsupportedKey),
                    Value::Map(_) => String::from("[object Object]"),
                    Value::Null => String::new(),
                    other => js_string(other),
                });
            }
            parts.join(",")
        }
        other => js_string(other),
    })
}

/// JavaScript `String(value)`.
pub(super) fn js_string(v: &Value) -> String {
    match v {
        Value::Null => String::from("null"),
        Value::Bool(b) => String::from(if *b { "true" } else { "false" }),
        Value::Num(f) | Value::Float(f) => num::js_number_to_string(*f),
        Value::Int(i) => i.clone(),
        Value::Str(s) | Value::Symbol(s) => s.clone(),
        Value::Time { days, nanos } => date_to_string(*days, *nanos),
        Value::Date { year, month, day } => date_to_string(civil::days_from_civil(*year, *month, *day), 0),
        Value::Binary(b) => b.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(","),
        Value::Seq(items) | Value::Tuple(items) => {
            items.iter().map(|x| if matches!(x, Value::Null) { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(",")
        }
        Value::Map(_) => String::from("[object Object]"),
    }
}

/// eemeli's stringifyKey for a key whose JavaScript value is not a
/// primitive: the key node written as flow YAML.
pub(super) fn eemeli_key(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Seq(items) => {
            if items.is_empty() {
                String::from("[]")
            } else {
                format!("[ {} ]", items.iter().map(eemeli_flow).collect::<Vec<_>>().join(", "))
            }
        }
        Value::Map(e) => {
            if e.is_empty() {
                String::from("{}")
            } else {
                format!("{{ {} }}", e.iter().map(|(k, x)| format!("{}: {}", eemeli_flow(k), eemeli_flow(x))).collect::<Vec<_>>().join(", "))
            }
        }
        other => js_string(other),
    }
}

fn eemeli_flow(v: &Value) -> String {
    match v {
        Value::Null => String::from("null"),
        Value::Seq(_) | Value::Map(_) => eemeli_key(v),
        other => js_string(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js4() {
        assert_eq!(resolve4(Js::V41, "1_000"), Tag::Int);
        assert_eq!(resolve4(Js::V43, "1_000"), Tag::Str);
        assert_eq!(resolve4(Js::V41, "0_7"), Tag::Float);
        assert_eq!(resolve4(Js::V41, "-.5"), Tag::Str);
        assert_eq!(resolve4(Js::V43, "1e400"), Tag::Str);
        assert_eq!(resolve4(Js::V41, "1e400"), Tag::Float);
        assert_eq!(construct4(Js::V41, Tag::Int, "010"), Ok(Value::Num(10.0)));
        assert_eq!(resolve5("+0x1F"), Value::Str(String::from("+0x1F")));
        assert_eq!(resolve5("0o10"), Value::Num(8.0));
        assert_eq!(resolve_eemeli(Js::Eemeli, "-0"), Value::Num(-0.0));
        assert_eq!(date_to_string(civil::days_from_civil(2001, 12, 14), 0), "Fri Dec 14 2001 00:00:00 GMT+0000 (Coordinated Universal Time)");
    }
}
