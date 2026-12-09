//! JSON-shaped values as GitHub Actions sees them, a JSON reader for
//! `fromJSON` input, and the two number formats GitHub uses.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// A value in a matrix: what `fromJSON` returns and what the workflow YAML
/// reader produces. Objects keep their key order, which decides job order and
/// default job names.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The value under `key`, compared case-insensitively (ASCII) as GitHub
    /// compares context property names.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(m) => m.iter().find(|(k, _)| eq_ignore_case(k, key)).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    /// Compact JSON, numbers the way GitHub's `toJSON` writes them.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        write_json(self, &mut out);
        out
    }
}

/// ASCII case-insensitive equality (GitHub's `OrdinalIgnoreCase` on the keys
/// and strings that occur in practice).
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).all(|(x, y)| x.eq_ignore_ascii_case(&y))
}

fn write_json(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&format_json_number(*n)),
        Value::String(s) => write_json_string(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_string(k, out);
                out.push(':');
                write_json(x, out);
            }
            out.push('}');
        }
    }
}

/// Append `s` as a JSON string literal.
pub fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ---------------------------------------------------------------------------
// Numbers. GitHub keeps every number as an IEEE double and prints it two ways:
//
// * `toJSON` (Newtonsoft): an integral value inside the Int64 range is written
//   as an integer, anything else with .NET's shortest round-trip format.
// * string conversion (default job names, `format()`, `${{ }}` in strings):
//   .NET "G15", i.e. 15 significant digits.

/// Decimal digits and exponent of `x` (x finite, > 0): `x = 0.d1d2d3... * 10^exp`
/// is NOT the convention; here `x = d1.d2d3... * 10^exp`.
fn sci_parts(x: f64, precision: Option<usize>) -> (Vec<u8>, i32) {
    let s = match precision {
        Some(p) => alloc::format!("{:.*e}", p - 1, x),
        None => alloc::format!("{:e}", x),
    };
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let mut digits: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
    while digits.len() > 1 && *digits.last().unwrap() == b'0' {
        digits.pop();
    }
    (digits, exp)
}

/// .NET general formatting of `digits` x 10^exp: fixed notation unless the
/// exponent is >= `sci_from` or < -5, then `d.dddE+XX`.
fn dotnet_general(neg: bool, digits: &[u8], exp: i32, sci_from: i32) -> String {
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if exp >= sci_from || exp < -5 {
        out.push(digits[0] as char);
        if digits.len() > 1 {
            out.push('.');
            for &d in &digits[1..] {
                out.push(d as char);
            }
        }
        out.push('E');
        out.push(if exp < 0 { '-' } else { '+' });
        let _ = write!(out, "{:02}", exp.unsigned_abs());
    } else if exp < 0 {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        for &d in digits {
            out.push(d as char);
        }
    } else {
        let int_len = exp as usize + 1;
        for i in 0..int_len {
            out.push(if i < digits.len() { digits[i] as char } else { '0' });
        }
        if digits.len() > int_len {
            out.push('.');
            for &d in &digits[int_len..] {
                out.push(d as char);
            }
        }
    }
    out
}

fn special(x: f64) -> Option<&'static str> {
    if x.is_nan() {
        Some("NaN")
    } else if x == f64::INFINITY {
        Some("Infinity")
    } else if x == f64::NEG_INFINITY {
        Some("-Infinity")
    } else {
        None
    }
}

/// A number as GitHub converts it to a string (`G15`): `3.1`, `1E+21`,
/// `1.23456789012346E+19`, `1.5E-07`.
pub fn format_number(x: f64) -> String {
    if let Some(s) = special(x) {
        return s.into();
    }
    if x == 0.0 {
        return "0".into(); // -0 included (observed: YAML `-0` shows as 0)
    }
    let (digits, exp) = sci_parts(x.abs(), Some(15));
    dotnet_general(x < 0.0, &digits, exp, 15)
}

/// A number as GitHub's `toJSON` writes it: the same `G15` text as
/// [`format_number`], integers included (observed for a `fromJSON` value:
/// 123456789012345678 prints as `1.23456789012346E+17`, 1e21 as `1E+21`).
pub fn format_json_number(x: f64) -> String {
    format_number(x)
}

/// A string read as a number the way GitHub expressions do
/// (`ExpressionUtility.ParseNumber` in actions/runner): surrounding white
/// space trimmed, empty is 0, a decimal number with optional sign, point
/// and exponent, `0x` hex or `0o` octal that fits 32 bits (two's
/// complement), `Infinity`, `-Infinity`; anything else is NaN.
pub fn parse_number_text(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    if is_decimal(t) {
        return t.parse().unwrap_or(f64::NAN);
    }
    let radix = |digits: &str, base: u32| -> f64 {
        let d = digits.trim_start_matches('0');
        match u64::from_str_radix(if d.is_empty() { "0" } else { d }, base) {
            Ok(n) if d.len() <= 11 && n <= u32::MAX as u64 => n as u32 as i32 as f64,
            _ => f64::NAN,
        }
    };
    if let Some(h) = t.strip_prefix("0x") {
        if !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return radix(h, 16);
        }
    } else if let Some(o) = t.strip_prefix("0o") {
        if !o.is_empty() && o.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
            return radix(o, 8);
        }
    } else if t == "Infinity" {
        return f64::INFINITY;
    } else if t == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    f64::NAN
}

/// `[+-]digits[.digits][(e|E)[+-]digits]`, at least one digit before the
/// exponent (what .NET accepts with AllowLeadingSign, AllowDecimalPoint and
/// AllowExponent).
fn is_decimal(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == b.len()
}

/// The number a primitive converts to when GitHub compares values of
/// different types: null 0, booleans 1 and 0, strings by
/// [`parse_number_text`]; arrays and objects NaN.
fn to_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => *n,
        Value::String(s) => parse_number_text(s),
        _ => f64::NAN,
    }
}

/// GitHub's `==` (`EvaluationResult.AbstractEqual` in actions/runner): like
/// JavaScript's loose equality, except strings compare ignoring case.
/// Values of different types compare as numbers when one side is a number,
/// boolean or null and the other a primitive: `12 == '12'`, `true == '1'`,
/// `null == 0`, but `true != 'true'` (NaN). Arrays and objects equal
/// nothing here (GitHub compares them by identity).
pub fn loose_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x == y,
        (Value::String(x), Value::String(y)) => eq_ignore_case(x, y),
        (Value::Array(_) | Value::Object(_), _) | (_, Value::Array(_) | Value::Object(_)) => false,
        // NaN compares unequal to everything, itself included.
        _ => to_number(a) == to_number(b),
    }
}

/// `x` rounded to 15 significant digits. Matrix values reach a job only
/// after this rounding (observed: 12345678901234567890 arrives as
/// 1.23456789012346E+19).
pub fn round15(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    alloc::format!("{:.14e}", x).parse().unwrap_or(x)
}

/// A copy of `v` with every number rounded by [`round15`].
pub fn round_numbers(v: &Value) -> Value {
    match v {
        Value::Number(n) => Value::Number(round15(*n)),
        Value::Array(a) => Value::Array(a.iter().map(round_numbers).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), round_numbers(x))).collect()),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------
// JSON reader (RFC 8259) for `fromJSON` input. Duplicate keys keep the last
// value, as Newtonsoft's JObject does, but stay at the first key's position.

#[derive(Debug, Clone, PartialEq)]
pub struct JsonError {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

impl core::fmt::Display for JsonError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "JSON line {} column {}: {}", self.line, self.column, self.message)
    }
}

pub fn parse_json(text: &str) -> Result<Value, JsonError> {
    let mut p = JsonParser { s: text.as_bytes(), i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(p.err("unexpected text after the JSON value"));
    }
    Ok(v)
}

struct JsonParser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl JsonParser<'_> {
    fn err(&self, msg: &str) -> JsonError {
        let before = &self.s[..self.i.min(self.s.len())];
        let line = before.iter().filter(|&&b| b == b'\n').count() as u32 + 1;
        let col = before.iter().rev().take_while(|&&b| b != b'\n').count() as u32 + 1;
        JsonError { line, column: col, message: msg.into() }
    }
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn value(&mut self) -> Result<Value, JsonError> {
        if self.depth > 512 {
            return Err(self.err("nesting deeper than 512"));
        }
        match self.s.get(self.i) {
            None => Err(self.err("expected a value, found end of input")),
            Some(b'{') => {
                self.i += 1;
                self.depth += 1;
                let mut m: Vec<(String, Value)> = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Value::Object(m));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return Err(self.err("expected a string key"));
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return Err(self.err("expected ':'"));
                    }
                    self.i += 1;
                    self.ws();
                    let v = self.value()?;
                    if let Some(slot) = m.iter_mut().find(|(x, _)| *x == k) {
                        slot.1 = v;
                    } else {
                        m.push((k, v));
                    }
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            self.depth -= 1;
                            return Ok(Value::Object(m));
                        }
                        _ => return Err(self.err("expected ',' or '}'")),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                self.depth += 1;
                let mut a = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Value::Array(a));
                }
                loop {
                    self.ws();
                    a.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            self.depth -= 1;
                            return Ok(Value::Array(a));
                        }
                        _ => return Err(self.err("expected ',' or ']'")),
                    }
                }
            }
            Some(b'"') => Ok(Value::String(self.string()?)),
            Some(b't') => self.word("true", Value::Bool(true)),
            Some(b'f') => self.word("false", Value::Bool(false)),
            Some(b'n') => self.word("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.err("expected a value")),
        }
    }
    fn word(&mut self, w: &str, v: Value) -> Result<Value, JsonError> {
        if self.s[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(self.err("expected a value"))
        }
    }
    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.i;
        if self.s[self.i] == b'-' {
            self.i += 1;
        }
        let digits = |p: &mut Self| {
            let st = p.i;
            while p.i < p.s.len() && p.s[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i - st
        };
        let int_start = self.i;
        let n = digits(self);
        if n == 0 || (n > 1 && self.s[int_start] == b'0') {
            return Err(self.err("invalid number"));
        }
        if self.s.get(self.i) == Some(&b'.') {
            self.i += 1;
            if digits(self) == 0 {
                return Err(self.err("invalid number"));
            }
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if digits(self) == 0 {
                return Err(self.err("invalid number"));
            }
        }
        let text = core::str::from_utf8(&self.s[start..self.i]).unwrap_or("0");
        text.parse::<f64>().map(Value::Number).map_err(|_| self.err("invalid number"))
    }
    fn string(&mut self) -> Result<String, JsonError> {
        self.i += 1; // opening quote
        let mut out = String::new();
        loop {
            let Some(&b) = self.s.get(self.i) else {
                return Err(self.err("unterminated string"));
            };
            match b {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let Some(&e) = self.s.get(self.i) else {
                        return Err(self.err("unterminated string"));
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let c = if (0xD800..0xDC00).contains(&hi) {
                                if self.s[self.i..].starts_with(b"\\u") {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err(self.err("unpaired surrogate"));
                                    }
                                    0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                                } else {
                                    return Err(self.err("unpaired surrogate"));
                                }
                            } else if (0xDC00..0xE000).contains(&hi) {
                                return Err(self.err("unpaired surrogate"));
                            } else {
                                hi
                            };
                            out.push(char::from_u32(c).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(self.err("invalid escape")),
                    }
                }
                0..=0x1f => return Err(self.err("control character in string")),
                _ => {
                    // Copy one UTF-8 sequence.
                    let len = utf8_len(b);
                    let end = (self.i + len).min(self.s.len());
                    match core::str::from_utf8(&self.s[self.i..end]) {
                        Ok(s) => out.push_str(s),
                        Err(_) => return Err(self.err("invalid UTF-8")),
                    }
                    self.i = end;
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, JsonError> {
        if self.i + 4 > self.s.len() {
            return Err(self.err("bad \\u escape"));
        }
        let h = core::str::from_utf8(&self.s[self.i..self.i + 4]).ok().and_then(|h| u32::from_str_radix(h, 16).ok());
        match h {
            Some(v) => {
                self.i += 4;
                Ok(v)
            }
            None => Err(self.err("bad \\u escape")),
        }
    }
}

pub(crate) fn utf8_len(b: u8) -> usize {
    match b {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g15() {
        assert_eq!(format_number(3.1), "3.1");
        assert_eq!(format_number(10.0), "10");
        assert_eq!(format_number(1e21), "1E+21");
        assert_eq!(format_number(1e15), "1E+15");
        assert_eq!(format_number(123456789012345.0), "123456789012345");
        assert_eq!(format_number(12345678901234567890.0), "1.23456789012346E+19");
        assert_eq!(format_number(1.5e-7), "1.5E-07");
        assert_eq!(format_number(0.0001), "0.0001");
        assert_eq!(format_number(0.1), "0.1");
        assert_eq!(format_number(-2.5), "-2.5");
    }

    #[test]
    fn json_numbers() {
        assert_eq!(format_json_number(3.1), "3.1");
        assert_eq!(format_json_number(1000.0), "1000");
        assert_eq!(format_json_number(-0.0), "0");
        assert_eq!(format_json_number(1e21), "1E+21");
        assert_eq!(format_json_number(1.5e-7), "1.5E-07");
        assert_eq!(format_json_number(round15(12345678901234567890.0)), "1.23456789012346E+19");
        assert_eq!(format_json_number(round15(123456789012345678.0)), "1.23456789012346E+17");
        assert_eq!(round15(0.1), 0.1);
    }

    #[test]
    fn loose() {
        let n = |x: f64| Value::Number(x);
        let st = |x: &str| Value::String(x.into());
        assert!(loose_equal(&n(12.0), &st("12")));
        assert!(loose_equal(&st(" 1.2e1 "), &n(12.0)));
        assert!(loose_equal(&st("Ubuntu"), &st("ubuntu")));
        assert!(!loose_equal(&Value::Bool(true), &st("true")));
        assert!(loose_equal(&Value::Bool(true), &st("1")));
        assert!(loose_equal(&Value::Null, &n(0.0)));
        assert!(loose_equal(&Value::Null, &st("")));
        assert!(!loose_equal(&Value::Null, &st("a")));
        assert!(loose_equal(&st("0x10"), &n(16.0)));
        assert!(loose_equal(&st("0xFFFFFFFF"), &n(-1.0)));
        assert!(loose_equal(&st("0o17"), &n(15.0)));
        assert!(!loose_equal(&st("0x100000000"), &n(4294967296.0)));
        assert!(!loose_equal(&n(f64::NAN), &n(f64::NAN)));
        assert!(!loose_equal(&st("1e"), &n(1.0)));
        assert!(!loose_equal(&st("."), &n(0.0)));
        assert!(loose_equal(&st(".5"), &n(0.5)));
        assert!(!loose_equal(&Value::Array(Vec::new()), &Value::Array(Vec::new())));
    }

    #[test]
    fn json_roundtrip() {
        let v = parse_json(r#"{"a":[1,2.5,"xé",true,null,{}],"b":{"c":"😀"}}"#).unwrap();
        assert_eq!(v.to_json(), "{\"a\":[1,2.5,\"x\u{e9}\",true,null,{}],\"b\":{\"c\":\"\u{1f600}\"}}");
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("01").is_err());
        assert!(parse_json("{\"a\":1} x").is_err());
    }
}
