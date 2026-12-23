//! JSON helpers over the workspace's [`jcs::Json`] value.
//!
//! [`Json`] keeps object members in insertion order, so a value built with
//! [`obj`] serializes with its keys in the order they were written. Numbers are
//! IEEE-754 doubles and serialize with the ECMAScript rule (`1`, `0.5`, `1e+21`),
//! which is what JavaScript clients produce and expect.
//!
//! ```
//! use mcpserve::json::{self, arr, n, obj, s};
//! let v = obj(vec![("name", s("a")), ("sizes", arr(vec![n(1), n(2.5)]))]);
//! assert_eq!(json::to_string(&v), r#"{"name":"a","sizes":[1,2.5]}"#);
//! let back = json::parse(&json::to_string(&v)).unwrap();
//! assert_eq!(json::as_str(json::get(&back, "name").unwrap()), Some("a"));
//! ```

use std::fmt;

pub use jcs::Json;

/// Deepest nesting of arrays and objects [`parse`] accepts.
///
/// The parser recurses once per level, so an unbounded depth would let one
/// hostile line (`[[[[...`) overflow the stack and kill the server. 128 is the
/// limit serde_json uses by default and far above any MCP message.
pub const MAX_DEPTH: usize = 128;

/// Why [`parse`] rejected a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Not well-formed JSON (RFC 8259).
    Syntax,
    /// Arrays and objects nested deeper than [`MAX_DEPTH`].
    TooDeep,
    /// A `\u` escape for half of a surrogate pair (`"\ud800"`). The grammar of
    /// JSON has it, and a [`Json`] string is Unicode text, which it is not. The
    /// text was read up to there.
    LoneSurrogate,
    /// A number beyond the range of a double (`1e999`). The text was read up to
    /// there.
    NotADouble,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Syntax => f.write_str("Invalid JSON"),
            ParseError::TooDeep => write!(f, "JSON nested deeper than {MAX_DEPTH} levels"),
            ParseError::LoneSurrogate => f.write_str("a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"),
            ParseError::NotADouble => f.write_str("a number is beyond the range of a 64-bit float"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parse one JSON document (RFC 8259). A duplicated object key keeps its first
/// position and its last value.
pub fn parse(text: &str) -> Result<Json, ParseError> {
    if nesting_exceeds(text.as_bytes(), MAX_DEPTH) {
        return Err(ParseError::TooDeep);
    }
    jcs::parse(text).map_err(|e| match e {
        jcs::Error::LoneSurrogate => ParseError::LoneSurrogate,
        jcs::Error::NotADouble => ParseError::NotADouble,
        _ => ParseError::Syntax,
    })
}

/// [`parse`], where U+FFFD stands in for each half of a surrogate pair and
/// `null` for each number beyond the doubles: what a text says apart from the
/// values that [`ParseError::LoneSurrogate`] and [`ParseError::NotADouble`] are
/// about.
pub(crate) fn parse_with_stand_ins(text: &str) -> Result<Json, ParseError> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut in_string = false;
    while let Some(c) = rest.chars().next() {
        let (len, stand_in) = if in_string && c == '\\' {
            match half_of_a_pair(rest) {
                Some(Half::First) if half_of_a_pair(&rest[6..]) == Some(Half::Second) => (12, None),
                Some(_) => (6, Some("\\ufffd")),
                // Another escape goes over whole: the quote of `\"` ends nothing.
                None => (1 + rest[1..].chars().next().map_or(0, char::len_utf8), None),
            }
        } else if !in_string && (c == '-' || c.is_ascii_digit()) {
            let len = rest.find(|c| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E')).unwrap_or(rest.len());
            match jcs::parse(&rest[..len]) {
                // The number ends before the run does: `1e999-5`.
                Err(jcs::Error::NotADouble) if rest[..len].parse::<f64>().is_err() => return Err(ParseError::Syntax),
                Err(jcs::Error::NotADouble) => (len, Some("null")),
                _ => (len, None),
            }
        } else {
            in_string ^= c == '"';
            (c.len_utf8(), None)
        };
        out.push_str(stand_in.unwrap_or(&rest[..len]));
        rest = &rest[len..];
    }
    parse(&out)
}

#[derive(PartialEq)]
enum Half {
    First,
    Second,
}

/// Which half of a surrogate pair the `\uXXXX` at the start of `text` is.
fn half_of_a_pair(text: &str) -> Option<Half> {
    match u16::from_str_radix(text.strip_prefix("\\u")?.get(..4)?, 16).ok()? {
        0xd800..=0xdbff => Some(Half::First),
        0xdc00..=0xdfff => Some(Half::Second),
        _ => None,
    }
}

/// True when `[`/`{` outside strings nest deeper than `limit`. Linear and
/// allocation-free; runs before the recursive parser sees the text.
fn nesting_exceeds(bytes: &[u8], limit: usize) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &c in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_string = false;
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > limit {
                    return true;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

/// A JSON object with members in the given order.
pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A JSON array.
pub fn arr(items: Vec<Json>) -> Json {
    Json::Array(items)
}

/// An array of strings.
pub fn strs<I, S>(items: I) -> Json
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    Json::Array(items.into_iter().map(|x| Json::String(x.into())).collect())
}

/// A JSON string.
pub fn s(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

/// A JSON number. Integers above 2^53 lose precision (JSON numbers are doubles).
pub fn n(value: impl IntoNumber) -> Json {
    Json::Number(value.into_f64())
}

/// A JSON boolean.
pub fn b(value: bool) -> Json {
    Json::Bool(value)
}

/// `null`.
pub fn null() -> Json {
    Json::Null
}

/// `value`, or `null` when absent.
pub fn opt(value: Option<Json>) -> Json {
    value.unwrap_or(Json::Null)
}

/// Numeric types [`n`] accepts.
pub trait IntoNumber {
    /// The value as a double.
    fn into_f64(self) -> f64;
}

macro_rules! into_number {
    ($($t:ty),*) => {$(
        impl IntoNumber for $t {
            fn into_f64(self) -> f64 {
                self as f64
            }
        }
    )*};
}
into_number!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32, f64);

// ---------------------------------------------------------------------------
// Access
// ---------------------------------------------------------------------------

/// Member `key` of an object (`None` for non-objects and missing keys).
pub fn get<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    match value {
        Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// The string, if `value` is one.
pub fn as_str(value: &Json) -> Option<&str> {
    match value {
        Json::String(text) => Some(text),
        _ => None,
    }
}

/// The number, if `value` is one.
pub fn as_f64(value: &Json) -> Option<f64> {
    match value {
        Json::Number(x) => Some(*x),
        _ => None,
    }
}

/// Largest integer a double holds exactly (2^53).
const EXACT_INT: f64 = 9_007_199_254_740_992.0;

/// The number as `u64`, if it is a non-negative integer no larger than 2^53
/// (`3` and `3.0` qualify; `3.5`, `-1` and `1e300` do not).
pub fn as_u64(value: &Json) -> Option<u64> {
    match value {
        Json::Number(x) if x.fract() == 0.0 && *x >= 0.0 && *x <= EXACT_INT => Some(*x as u64),
        _ => None,
    }
}

/// The number as `i64`, if it is an integer of magnitude at most 2^53.
pub fn as_i64(value: &Json) -> Option<i64> {
    match value {
        Json::Number(x) if x.fract() == 0.0 && x.abs() <= EXACT_INT => Some(*x as i64),
        _ => None,
    }
}

/// The boolean, if `value` is one.
pub fn as_bool(value: &Json) -> Option<bool> {
    match value {
        Json::Bool(v) => Some(*v),
        _ => None,
    }
}

/// The items, if `value` is an array.
pub fn as_array(value: &Json) -> Option<&[Json]> {
    match value {
        Json::Array(items) => Some(items),
        _ => None,
    }
}

/// The members in order, if `value` is an object.
pub fn as_object(value: &Json) -> Option<&[(String, Json)]> {
    match value {
        Json::Object(pairs) => Some(pairs),
        _ => None,
    }
}

/// The JSON Schema type name of `value`: `null`, `boolean`, `number`,
/// `string`, `array` or `object`.
pub fn type_name(value: &Json) -> &'static str {
    match value {
        Json::Null => "null",
        Json::Bool(_) => "boolean",
        Json::Number(_) => "number",
        Json::String(_) => "string",
        Json::Array(_) => "array",
        Json::Object(_) => "object",
    }
}

/// JSON equality: numbers by value, arrays in order, objects as unordered
/// member sets (`{"a":1,"b":2}` equals `{"b":2,"a":1}`).
pub fn equal(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::Bool(x), Json::Bool(y)) => x == y,
        (Json::Number(x), Json::Number(y)) => x == y,
        (Json::String(x), Json::String(y)) => x == y,
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equal(p, q)),
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && equal(v, v2)))
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Serialization
// ---------------------------------------------------------------------------

/// Serialize on one line with members in insertion order. The output never
/// contains a raw newline, so it is safe as one stdio message.
pub fn to_string(value: &Json) -> String {
    let mut out = String::new();
    write(value, None, 0, &mut out);
    out
}

/// Serialize with two-space indentation.
pub fn to_string_pretty(value: &Json) -> String {
    let mut out = String::new();
    write(value, Some(2), 0, &mut out);
    out
}

fn write(value: &Json, indent: Option<usize>, depth: usize, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        // Non-finite doubles have no JSON form; JSON.stringify writes null.
        Json::Number(x) => out.push_str(&jcs::format_number(*x)),
        Json::String(text) => write_string(text, out),
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(indent, depth + 1, out);
                write(item, indent, depth + 1, out);
            }
            newline(indent, depth, out);
            out.push(']');
        }
        Json::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (key, item)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(indent, depth + 1, out);
                write_string(key, out);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write(item, indent, depth + 1, out);
            }
            newline(indent, depth, out);
            out.push('}');
        }
    }
}

fn newline(indent: Option<usize>, depth: usize, out: &mut String) {
    if let Some(width) = indent {
        out.push('\n');
        for _ in 0..width * depth {
            out.push(' ');
        }
    }
}

/// JSON string with the minimal escaping `JSON.stringify` uses.
pub(crate) fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.push(HEX[(c as usize) >> 4] as char);
                out.push(HEX[(c as usize) & 0xf] as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_compact_and_pretty_in_insertion_order() {
        let v = obj(vec![("b", n(1)), ("a", arr(vec![s("x\n\"y\""), null(), b(true)])), ("c", obj(vec![]))]);
        assert_eq!(to_string(&v), r#"{"b":1,"a":["x\n\"y\"",null,true],"c":{}}"#);
        assert_eq!(
            to_string_pretty(&v),
            "{\n  \"b\": 1,\n  \"a\": [\n    \"x\\n\\\"y\\\"\",\n    null,\n    true\n  ],\n  \"c\": {}\n}"
        );
    }

    #[test]
    fn output_parses_back_and_has_no_raw_newline() {
        let v = obj(vec![("k", s("tab\t ctl\u{1}\u{1f} é 한 \u{2028}")), ("n", n(42)), ("f", n(-0.5)), ("big", n(1e21))]);
        let text = to_string(&v);
        assert!(!text.contains('\n') && !text.contains('\r'));
        assert_eq!(text, "{\"k\":\"tab\\t ctl\\u0001\\u001f é 한 \u{2028}\",\"n\":42,\"f\":-0.5,\"big\":1e+21}");
        let back = parse(&text).expect("own output is valid JSON");
        assert_eq!(back, v);
    }

    #[test]
    fn non_finite_numbers_serialize_as_null() {
        assert_eq!(to_string(&arr(vec![n(f64::NAN), n(f64::INFINITY)])), "[null,null]");
    }

    #[test]
    fn depth_limit_rejects_hostile_nesting_without_recursing() {
        let ok = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        assert!(parse(&ok).is_ok());
        let deep = "[".repeat(MAX_DEPTH + 1) + &"]".repeat(MAX_DEPTH + 1);
        assert_eq!(parse(&deep), Err(ParseError::TooDeep));
        // A million unclosed brackets: rejected by the scan, the parser never runs.
        assert_eq!(parse(&"[".repeat(1_000_000)), Err(ParseError::TooDeep));
        // Brackets inside strings do not count.
        let quoted = format!("[\"{}\"]", "[{".repeat(10_000));
        assert!(parse(&quoted).is_ok());
        // An escaped quote does not end the string.
        let tricky = format!("[\"\\\"{}\"]", "[".repeat(500));
        assert!(parse(&tricky).is_ok());
    }

    #[test]
    fn syntax_errors() {
        for bad in ["", "{", "{\"a\":}", "[1,]", "01", "\"\\x\"", "nul", "{} {}", "\u{feff}{}"] {
            assert_eq!(parse(bad), Err(ParseError::Syntax), "{bad:?}");
        }
    }

    #[test]
    fn values_no_json_holds_have_stand_ins() {
        // A pair stays, an escaped backslash starts no escape, and a number in
        // a string is none.
        for (text, error, stand_in) in [
            (r#"["\ud800"]"#, ParseError::LoneSurrogate, "[\"\u{fffd}\"]"),
            (r#"["\udc00\ud800","\ud83d\ude00"]"#, ParseError::LoneSurrogate, "[\"\u{fffd}\u{fffd}\",\"\u{1f600}\"]"),
            (r#"["\uD83D\uD83D\uDE00"]"#, ParseError::LoneSurrogate, "[\"\u{fffd}\u{1f600}\"]"),
            (r#"{"\udfff\\ud800":"\"\ud800"}"#, ParseError::LoneSurrogate, "{\"\u{fffd}\\\\ud800\":\"\\\"\u{fffd}\"}"),
            (r#"[1e999,-1.5E+400,2,"1e999"]"#, ParseError::NotADouble, r#"[null,null,2,"1e999"]"#),
            (r#"["é\udc00",1e999]"#, ParseError::LoneSurrogate, "[\"é\u{fffd}\",null]"),
        ] {
            assert_eq!(parse(text), Err(error), "{text}");
            assert_eq!(parse_with_stand_ins(text).map(|v| to_string(&v)).as_deref(), Ok(stand_in), "{text}");
        }
        let long = "9".repeat(400);
        assert_eq!(parse(&long), Err(ParseError::NotADouble));
        assert_eq!(parse_with_stand_ins(&long), Ok(Json::Null));
        // Nothing stands in for what is not JSON.
        for bad in [
            "", "[1e999-5]", "[1e999.5]", "[1e999e1]", "[01e999]", "[1.e999]", "[-]", "[+1e999]", "[1e999", r#"["\ud800]"#, r#"["\ud80"]"#, r#"["\ud800\u12"]"#, r#"["\ud800\x"]"#,
            r#"["\ud800\é"]"#, r#"["\"#, r#"["\u"#, r#"["\ud800"#, r#"["\ud800\"#, r#"["\u+800"]"#, r#"["\ud8é"]"#,
        ] {
            assert_eq!(parse_with_stand_ins(bad), Err(ParseError::Syntax), "{bad:?}");
        }
        assert_eq!(parse_with_stand_ins(&format!("[1e999,{}", "[".repeat(200))), Err(ParseError::TooDeep));
    }

    #[test]
    fn accessors() {
        let v = parse(r#"{"s":"x","i":3,"f":3.5,"neg":-2,"big":1e300,"b":false,"a":[1],"o":{}}"#).unwrap();
        assert_eq!(as_str(get(&v, "s").unwrap()), Some("x"));
        assert_eq!(as_u64(get(&v, "i").unwrap()), Some(3));
        assert_eq!(as_u64(get(&v, "f").unwrap()), None);
        assert_eq!(as_u64(get(&v, "neg").unwrap()), None);
        assert_eq!(as_i64(get(&v, "neg").unwrap()), Some(-2));
        assert_eq!(as_u64(get(&v, "big").unwrap()), None);
        assert_eq!(as_f64(get(&v, "f").unwrap()), Some(3.5));
        assert_eq!(as_bool(get(&v, "b").unwrap()), Some(false));
        assert_eq!(as_array(get(&v, "a").unwrap()).map(|a| a.len()), Some(1));
        assert_eq!(as_object(get(&v, "o").unwrap()).map(|o| o.len()), Some(0));
        assert!(get(&v, "missing").is_none());
        assert!(get(&n(1), "x").is_none());
        assert_eq!(type_name(&v), "object");
        assert_eq!(strs(["a", "b"]), arr(vec![s("a"), s("b")]));
        assert_eq!(opt(None), Json::Null);
        assert_eq!(n(7u8), n(7.0));
    }

    #[test]
    fn equality_ignores_member_order_only() {
        let a = parse(r#"{"a":1,"b":[1,{"c":2,"d":3}]}"#).unwrap();
        let b = parse(r#"{"b":[1,{"d":3,"c":2}],"a":1.0}"#).unwrap();
        assert!(equal(&a, &b));
        let c = parse(r#"{"b":[{"d":3,"c":2},1],"a":1}"#).unwrap();
        assert!(!equal(&a, &c));
        assert!(!equal(&parse("{\"a\":1}").unwrap(), &parse("{\"a\":1,\"b\":2}").unwrap()));
        assert!(!equal(&n(1), &s("1")));
    }
}
