//! The Go readers: gopkg.in/yaml.v2 2.4.0 and yaml.v3 3.0.1 (resolve.go),
//! go.yaml.in/yaml/v4 4.0.0 (internal/libyaml/resolver.go, under
//! compose-go), Go's strconv and time.Parse as they use them, and the JSON
//! conversion of sigs.k8s.io/yaml (kubectl).

use alloc::format;
use alloc::string::String;

use super::civil;
use super::num;
use super::{Refusal, Value};

/// Which go-yaml.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum V {
    V2,
    V3,
    V4,
}

fn lower(c: u8) -> u8 {
    c | 0x20
}

/// strconv's underscoreOK: `_` only between digits (or after a base
/// prefix).
fn underscore_ok(s: &str) -> bool {
    let b = s.as_bytes();
    let mut saw = b'^';
    let mut i = 0;
    let mut s0 = b;
    if !s0.is_empty() && (s0[0] == b'-' || s0[0] == b'+') {
        s0 = &s0[1..];
    }
    let mut hex = false;
    if s0.len() >= 2 && s0[0] == b'0' && matches!(lower(s0[1]), b'b' | b'o' | b'x') {
        i = 2;
        saw = b'0';
        hex = lower(s0[1]) == b'x';
    }
    while i < s0.len() {
        let c = s0[i];
        if c.is_ascii_digit() || (hex && (b'a'..=b'f').contains(&lower(c))) {
            saw = b'0';
        } else if c == b'_' {
            if saw != b'0' {
                return false;
            }
            saw = b'_';
        } else {
            if saw == b'_' {
                return false;
            }
            saw = b'!';
        }
        i += 1;
    }
    saw != b'_'
}

/// strconv.ParseUint(s, 0, 64) as a decimal magnitude; `None` on any error
/// (syntax or range: go-yaml treats both alike).
fn parse_uint0(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let b = s.as_bytes();
    let (radix, digits) = if b[0] == b'0' {
        if b.len() >= 3 && lower(b[1]) == b'b' {
            (2, &s[2..])
        } else if b.len() >= 3 && lower(b[1]) == b'o' {
            (8, &s[2..])
        } else if b.len() >= 3 && lower(b[1]) == b'x' {
            (16, &s[2..])
        } else {
            (8, &s[1..])
        }
    } else {
        (10, s)
    };
    let mut clean = String::new();
    let mut underscores = false;
    for c in digits.chars() {
        if c == '_' {
            underscores = true;
            continue;
        }
        if !c.is_digit(radix) {
            return None;
        }
        clean.push(c);
    }
    if underscores && !underscore_ok(s) {
        return None;
    }
    let mag = if clean.is_empty() { String::from("0") } else { num::radix_to_decimal(&clean, radix) };
    if num::cmp_mag(&mag, num::U64_MAX) == core::cmp::Ordering::Greater {
        return None;
    }
    Some(mag)
}

/// strconv.ParseInt(s, 0, 64).
fn parse_int0(s: &str) -> Option<String> {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let mag = parse_uint0(body)?;
    if !num::fits_signed(neg, &mag, num::I64_MAX, num::I64_MIN_MAG) {
        return None;
    }
    Some(num::signed(neg, &mag))
}

/// strconv.ParseFloat(s, 64) for decimal text: `None` on a syntax error or
/// overflow (underflow gives zero, as in Go). Infinity/NaN words and hex
/// floats are accepted as in Go.
pub(super) fn parse_float(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let (neg, body) = match b.first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let lw = body.to_ascii_lowercase();
    if lw == "inf" || lw == "infinity" {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    if lw == "nan" {
        return Some(f64::NAN);
    }
    if lw.starts_with("0x") {
        return None; // hex floats never reach here from the YAML resolvers
    }
    let bb = body.as_bytes();
    let mut i = 0;
    let mut clean = String::new();
    let mut sawdigits = false;
    let mut sawdot = false;
    let mut underscores = false;
    while i < bb.len() {
        let c = bb[i];
        if c == b'_' {
            underscores = true;
        } else if c == b'.' {
            if sawdot {
                break;
            }
            sawdot = true;
            clean.push('.');
        } else if c.is_ascii_digit() {
            sawdigits = true;
            clean.push(c as char);
        } else {
            break;
        }
        i += 1;
    }
    if !sawdigits {
        return None;
    }
    if i < bb.len() && lower(bb[i]) == b'e' {
        i += 1;
        clean.push('e');
        if i < bb.len() && (bb[i] == b'+' || bb[i] == b'-') {
            clean.push(bb[i] as char);
            i += 1;
        }
        if i >= bb.len() || !bb[i].is_ascii_digit() {
            return None;
        }
        while i < bb.len() && (bb[i].is_ascii_digit() || bb[i] == b'_') {
            if bb[i] == b'_' {
                underscores = true;
            } else {
                clean.push(bb[i] as char);
            }
            i += 1;
        }
    }
    if i != bb.len() {
        return None;
    }
    if underscores && !underscore_ok(&s[..s.len()]) {
        return None;
    }
    let v: f64 = clean.parse().ok()?;
    if v.is_infinite() {
        return None; // ErrRange
    }
    Some(if neg { -v } else { v })
}

/// `^[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?$`
fn yaml_style_float(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > d0 {
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        if i >= b.len() || b[i] != b'.' {
            return false;
        }
        i += 1;
        let f0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == f0 {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            i += 1;
        }
        let e0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e0 {
            return false;
        }
    }
    i == b.len()
}

/// time.Parse's getnum: one or two digits (two when `fixed`).
fn getnum(s: &[u8], fixed: bool) -> Option<(u32, &[u8])> {
    if s.is_empty() || !s[0].is_ascii_digit() {
        return None;
    }
    if s.len() < 2 || !s[1].is_ascii_digit() {
        if fixed {
            return None;
        }
        return Some(((s[0] - b'0') as u32, &s[1..]));
    }
    Some((((s[0] - b'0') * 10 + (s[1] - b'0')) as u32, &s[2..]))
}

/// go-yaml's parseTimestamp: time.Parse with the layouts
/// "2006-1-2T15:4:5.999999999Z07:00", the same with "t",
/// "2006-1-2 15:4:5.999999999" and "2006-1-2".
pub(super) fn parse_timestamp(s: &str) -> Option<(i64, u64)> {
    let b = s.as_bytes();
    let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if n != 4 || n == b.len() || b[4] != b'-' {
        return None;
    }
    let year = civil::num(&s[..4]) as i64;
    let date = |r: &[u8]| -> Option<(u32, u32, usize)> {
        let r0 = r.len();
        let r = r.strip_prefix(b"-")?;
        let (month, r) = getnum(r, false)?;
        let r = r.strip_prefix(b"-")?;
        let (day, r) = getnum(r, false)?;
        Some((month, day, r0 - r.len()))
    };
    let (month, day, used) = date(&b[4..])?;
    let rest = &b[4 + used..];
    let valid_date = |m: u32, d: u32| (1..=12).contains(&m) && d >= 1 && d <= civil::days_in_month(year, m);
    if rest.is_empty() {
        if !valid_date(month, day) {
            return None;
        }
        let days = civil::days_from_civil(year, month, day);
        return Some((days, 0));
    }
    let (with_zone, r) = match rest[0] {
        b'T' | b't' => (true, &rest[1..]),
        // time.Parse: a space in the layout matches a run of spaces.
        b' ' => (false, &rest[rest.iter().take_while(|&&c| c == b' ').count()..]),
        _ => return None,
    };
    let (hour, r) = getnum(r, false)?;
    if hour >= 24 {
        return None;
    }
    let r = r.strip_prefix(b":")?;
    let (min, r) = getnum(r, false)?;
    if min >= 60 {
        return None;
    }
    let r = r.strip_prefix(b":")?;
    let (sec, mut r) = getnum(r, false)?;
    if sec >= 60 {
        return None;
    }
    let mut nanos: u64 = 0;
    if r.len() >= 2 && (r[0] == b'.' || r[0] == b',') && r[1].is_ascii_digit() {
        let k = 1 + r[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        let digits = &r[1..k.min(10)];
        let mut ns: u64 = 0;
        for d in digits {
            ns = ns * 10 + (d - b'0') as u64;
        }
        for _ in digits.len()..9 {
            ns *= 10;
        }
        nanos = ns;
        r = &r[k..];
    }
    let mut offset: i64 = 0;
    if with_zone {
        if r.first() == Some(&b'Z') {
            r = &r[1..];
        } else {
            if r.len() < 6 || r[3] != b':' {
                return None;
            }
            let (hh, _) = getnum(&r[1..3], true)?;
            let (mm, _) = getnum(&r[4..6], true)?;
            if hh > 24 || mm > 60 {
                return None;
            }
            offset = (hh as i64 * 60 + mm as i64) * 60;
            match r[0] {
                b'+' => {}
                b'-' => offset = -offset,
                _ => return None,
            }
            r = &r[6..];
        }
    }
    if !r.is_empty() || !valid_date(month, day) {
        return None;
    }
    Some(civil::instant(year, month, day, hour, min, sec, nanos, offset))
}

/// What go-yaml's resolve gives: the resolved short tag and value.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum R {
    Null,
    Bool(bool),
    Int(String),
    Float(f64),
    Str,
    Merge,
    Time(i64, u64),
    /// An unresolvable tag (a custom tag, or `!` in v2): the text as is.
    Other,
}

fn map_lookup(v: V, s: &str) -> Option<R> {
    Some(match s {
        "" | "~" | "null" | "Null" | "NULL" => R::Null,
        "true" | "True" | "TRUE" => R::Bool(true),
        "false" | "False" | "FALSE" => R::Bool(false),
        "y" | "Y" | "yes" | "Yes" | "YES" | "on" | "On" | "ON" if v == V::V2 => R::Bool(true),
        "n" | "N" | "no" | "No" | "NO" | "off" | "Off" | "OFF" if v == V::V2 => R::Bool(false),
        ".nan" | ".NaN" | ".NAN" => R::Float(f64::NAN),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => R::Float(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => R::Float(f64::NEG_INFINITY),
        "-0" | "-0.0" if v == V::V4 => R::Float(-0.0),
        "<<" => R::Merge,
        _ => return None,
    })
}

/// Short form of a tag (`!!int`), as go-yaml compares them.
pub(super) fn short_tag(tag: &str) -> String {
    match tag.strip_prefix("tag:yaml.org,2002:") {
        Some(rest) => format!("!!{rest}"),
        None => String::from(tag),
    }
}

/// resolve(tag, in): `tag` is "" for an untagged plain scalar, else the
/// short tag. Errors are go-yaml's "cannot decode/construct" failures.
pub(super) fn resolve(v: V, tag: &str, s: &str) -> Result<R, Refusal> {
    let resolvable = matches!(tag, "" | "!!str" | "!!bool" | "!!int" | "!!float" | "!!null" | "!!timestamp");
    if !resolvable {
        return Ok(if tag == "!!binary" {
            R::Other
        } else if tag == "!!merge" && v != V::V2 {
            R::Merge
        } else {
            R::Other
        });
    }
    let r = resolve_inner(v, tag, s);
    let rtag = match &r {
        R::Null => "!!null",
        R::Bool(_) => "!!bool",
        R::Int(_) => "!!int",
        R::Float(_) => "!!float",
        R::Str | R::Other => "!!str",
        R::Merge => "!!merge",
        R::Time(..) => "!!timestamp",
    };
    if tag.is_empty() || tag == rtag || tag == "!!str" {
        return Ok(if tag == "!!str" { R::Str } else { r });
    }
    if tag == "!!float" {
        if let R::Int(i) = &r {
            return Ok(R::Float(num::decimal_to_f64(i)));
        }
    }
    Err(Refusal::BadValue)
}

fn resolve_inner(v: V, tag: &str, s: &str) -> R {
    if tag == "!!str" {
        return R::Str;
    }
    let first = s.as_bytes().first().copied();
    let hint = match first {
        None => b'N',
        Some(b'+' | b'-') => b'S',
        Some(b'0'..=b'9') => b'D',
        Some(b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O' | b'~') => b'M',
        Some(b'<') if v == V::V4 => b'M',
        Some(b'.') => b'.',
        _ => 0,
    };
    if hint == 0 {
        return R::Str;
    }
    if let Some(r) = map_lookup(v, s) {
        return r;
    }
    match hint {
        b'.' => match parse_float(s) {
            Some(f) => R::Float(f),
            None => R::Str,
        },
        b'D' | b'S' => {
            if tag.is_empty() || tag == "!!timestamp" {
                if let Some((d, n)) = parse_timestamp(s) {
                    return R::Time(d, n);
                }
            }
            let plain: String = s.chars().filter(|&c| c != '_').collect();
            if let Some(i) = parse_int0(&plain) {
                return R::Int(i);
            }
            let unsigned = if v == V::V4 { plain.strip_prefix('+').unwrap_or(&plain) } else { &plain };
            if let Some(u) = parse_uint0(unsigned) {
                if !unsigned.starts_with('-') && !unsigned.starts_with('+') {
                    return R::Int(u);
                }
            }
            if yaml_style_float(&plain) {
                if let Some(f) = parse_float(&plain) {
                    return R::Float(f);
                }
            }
            R::Str
        }
        _ => R::Str,
    }
}

/// encoding/base64 StdEncoding.DecodeString after go-yaml: padding
/// required, `\r` and `\n` ignored.
pub(super) fn base64(s: &str) -> Option<alloc::vec::Vec<u8>> {
    if s.bytes().any(|c| matches!(c, b' ' | b'\t')) {
        return None;
    }
    super::java::base64_decode(s, true)
}

/// A decoded `!!binary` as a Go string: text when it is UTF-8, else bytes.
pub(super) fn bytes_value(b: alloc::vec::Vec<u8>) -> Value {
    match String::from_utf8(b) {
        Ok(s) => Value::Str(s),
        Err(e) => Value::Binary(e.into_bytes()),
    }
}

/// Go `==` between interface{} map keys: NaN is never equal to anything.
pub(super) fn key_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x == y,
        _ => a == b,
    }
}

/// sigs.k8s.io/yaml's key conversion: the string a go-yaml v2 key becomes
/// in JSON, or why it cannot.
pub(super) fn k8s_key(k: &Value) -> Result<String, Refusal> {
    match k {
        Value::Str(s) => Ok(s.clone()),
        Value::Binary(b) => Ok(go_json_string(b)),
        Value::Int(i) => {
            if num::fits_signed(i.starts_with('-'), i.trim_start_matches('-'), num::I64_MAX, num::I64_MIN_MAG) {
                Ok(i.clone())
            } else {
                Err(Refusal::UnsupportedKey) // uint64
            }
        }
        Value::Float(f) => {
            let s = num::go_format_g32(*f);
            Ok(match s.as_str() {
                "+Inf" => String::from(".inf"),
                "-Inf" => String::from("-.inf"),
                "NaN" => String::from(".nan"),
                _ => s,
            })
        }
        Value::Bool(b) => Ok(String::from(if *b { "true" } else { "false" })),
        _ => Err(Refusal::UnsupportedKey),
    }
}

/// Go's encoding/json replaces each invalid UTF-8 byte with U+FFFD.
fn go_json_string(b: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        match core::str::from_utf8(&b[i..]) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let good = e.valid_up_to();
                out.push_str(core::str::from_utf8(&b[i..i + good]).unwrap_or(""));
                out.push('\u{fffd}');
                i += good + e.error_len().unwrap_or(b.len() - i - good).max(1);
            }
        }
    }
    out
}

/// A go-yaml v2 value converted to JSON and decoded back with UseNumber, as
/// the recorded k8s driver does: a float JSON token with no `.`, `e` or `E`
/// reads back as an integer.
pub(super) fn k8s_json(v: Value) -> Result<Value, Refusal> {
    Ok(match v {
        Value::Float(f) => {
            if !f.is_finite() {
                return Err(Refusal::JsonUnsupported);
            }
            let a = f.abs();
            if a != 0.0 && (a < 1e-6 || a >= 1e21) {
                Value::Float(f)
            } else {
                let t = go_fixed(f);
                if t.contains('.') { Value::Float(f) } else { Value::Int(t) }
            }
        }
        Value::Binary(b) => Value::Str(go_json_string(&b)),
        Value::Seq(items) => Value::Seq(items.into_iter().map(k8s_json).collect::<Result<_, _>>()?),
        Value::Map(entries) => {
            let mut out: alloc::vec::Vec<(Value, Value)> = alloc::vec::Vec::new();
            for (k, x) in entries {
                let key = Value::Str(k8s_key(&k)?);
                let val = k8s_json(x)?;
                if let Some(slot) = out.iter_mut().find(|(k2, _)| *k2 == key) {
                    // keys that collide once stringified: Go's map order decides
                    if slot.1.canonical() != val.canonical() {
                        return Err(Refusal::Nondeterministic);
                    }
                } else {
                    out.push((key, val));
                }
            }
            Value::Map(out)
        }
        other => other,
    })
}

/// strconv.FormatFloat(f, 'f', -1, 64).
fn go_fixed(f: f64) -> String {
    if f == 0.0 {
        return String::from(if f.is_sign_negative() { "-0" } else { "0" });
    }
    let (d, e) = num::shortest(f);
    let sign = if f < 0.0 { "-" } else { "" };
    let dp = e + 1;
    let nd = d.len() as i32;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves() {
        assert_eq!(resolve(V::V2, "", "y"), Ok(R::Bool(true)));
        assert_eq!(resolve(V::V3, "", "y"), Ok(R::Str));
        assert_eq!(resolve(V::V3, "", "0o10"), Ok(R::Int(String::from("8"))));
        assert_eq!(resolve(V::V3, "", "010"), Ok(R::Int(String::from("8"))));
        assert_eq!(resolve(V::V3, "", "1_000"), Ok(R::Int(String::from("1000"))));
        assert_eq!(resolve(V::V3, "", "1e400"), Ok(R::Str));
        assert_eq!(resolve(V::V3, "", "-9223372036854775809"), Ok(R::Float(-9223372036854775809.0)));
        assert_eq!(resolve(V::V3, "", ".5_5"), Ok(R::Float(0.55)));
        assert_eq!(resolve(V::V4, "", "-0"), Ok(R::Float(-0.0)));
        assert_eq!(resolve(V::V3, "!!float", "10"), Ok(R::Float(10.0)));
        assert!(parse_timestamp("2001-12-14t21:59:43.10-05:00").is_some());
        assert!(parse_timestamp("2001-12-14 21:59:43.10 -5").is_none());
    }
}
