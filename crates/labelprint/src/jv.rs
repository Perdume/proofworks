//! Reading the JSON the page sends (options), on top of the strict `jsonguard` parser,
//! and writing JSON string literals.

use jsonguard::Value;

/// Parse a JSON document; an empty document is `{}`.
pub fn parse(bytes: &[u8]) -> Result<Value, String> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Object(Vec::new()));
    }
    jsonguard::parse(bytes).map_err(|e| format!("JSON을 읽지 못했어요 ({e:?})"))
}

/// The member `key` of an object.
pub fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            let k: Vec<u16> = key.encode_utf16().collect();
            m.iter().rev().find(|(n, _)| *n == k).map(|(_, v)| v)
        }
        _ => None,
    }
}

/// A string value (unpaired surrogates become U+FFFD).
pub fn as_str(v: &Value) -> Option<String> {
    match v {
        Value::String(u) => Some(String::from_utf16_lossy(u)),
        _ => None,
    }
}

/// A whole number value in `0..=u32::MAX`.
pub fn as_u32(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => n.raw.parse().ok(),
        Value::String(_) => as_str(v)?.trim().parse().ok(),
        _ => None,
    }
}

/// `key` as a string, or `""`.
pub fn str_of(v: &Value, key: &str) -> String {
    get(v, key).and_then(as_str).unwrap_or_default()
}

/// `key` as a boolean (absent: `default`).
pub fn bool_of(v: &Value, key: &str, default: bool) -> bool {
    match get(v, key) {
        Some(Value::Bool(b)) => *b,
        _ => default,
    }
}

/// `key` as an array (absent: empty).
pub fn arr_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    match get(v, key) {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

/// `s` as a JSON string literal (quotes, backslash, controls, U+2028/9 escaped).
pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    push(&mut o, s);
    o
}

/// Append `s` as a JSON string literal.
pub fn push(o: &mut String, s: &str) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

/// A JSON array of string literals.
pub fn strings<S: AsRef<str>>(items: &[S]) -> String {
    let mut o = String::from("[");
    for (i, s) in items.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        push(&mut o, s.as_ref());
    }
    o.push(']');
    o
}

/// A number value (or a numeric string).
pub fn as_f64(v: &Value) -> Option<f64> {
    let x: f64 = match v {
        Value::Number(n) => n.raw.parse().ok()?,
        Value::String(_) => as_str(v)?.trim().parse().ok()?,
        _ => return None,
    };
    x.is_finite().then_some(x)
}

/// `key` as a number.
pub fn f64_of(v: &Value, key: &str) -> Option<f64> {
    get(v, key).and_then(as_f64)
}

/// `key` as a whole number.
pub fn u32_of(v: &Value, key: &str) -> Option<u32> {
    get(v, key).and_then(as_u32)
}
