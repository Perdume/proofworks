//! JSON in and out, with no third-party code.
//!
//! Parsing is the workspace's own strict RFC 8259 parser (`jcs::parse`); this
//! module adds a writer that keeps object keys in insertion order (so output
//! reads naturally) and a handful of builders and accessors.

pub use jcs::Json;

/// Parse a JSON document. `None` when it is not well-formed, and when it is
/// nested deeper than 128 levels: `jcs::parse` recurses once per level and
/// has no limit of its own, so it is only handed what the strict parser of
/// `jsonguard` (which stops there) has read.
pub fn parse(text: &str) -> Option<Json> {
    jsonguard::parse(text.as_bytes()).ok()?;
    jcs::parse(text).ok()
}

/// A JSON string value.
pub fn s(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

/// A JSON number from a count or offset.
pub fn n(value: usize) -> Json {
    Json::Number(value as f64)
}

/// A JSON object from `(key, value)` pairs, in the order given.
pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A JSON array.
pub fn arr(items: Vec<Json>) -> Json {
    Json::Array(items)
}

/// `value` as an optional string: `null` when absent.
pub fn opt(value: &Option<String>) -> Json {
    match value {
        Some(v) => Json::String(v.clone()),
        None => Json::Null,
    }
}

/// Look up `key` in an object.
pub fn get<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    match value {
        Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// The string inside a JSON string value.
pub fn as_str(value: &Json) -> Option<&str> {
    match value {
        Json::String(s) => Some(s),
        _ => None,
    }
}

/// The items of a JSON array.
pub fn as_array(value: &Json) -> Option<&[Json]> {
    match value {
        Json::Array(items) => Some(items),
        _ => None,
    }
}

/// The value of a JSON boolean.
pub fn as_bool(value: &Json) -> Option<bool> {
    match value {
        Json::Bool(b) => Some(*b),
        _ => None,
    }
}

/// Serialize on one line.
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
        Json::Number(x) => {
            if x.is_finite() {
                out.push_str(&jcs::format_number(*x));
            } else {
                out.push_str("null");
            }
        }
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

fn write_string(text: &str, out: &mut String) {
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
                out.push_str("\\u");
                let code = c as u32;
                for shift in [12u32, 8, 4, 0] {
                    let digit = (code >> shift) & 0xf;
                    out.push(char::from_digit(digit, 16).unwrap_or('0'));
                }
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
    fn writes_compact_and_pretty() {
        let v = obj(vec![("a", n(1)), ("b", arr(vec![s("x\n\"y\""), Json::Null, Json::Bool(true)])), ("c", obj(vec![]))]);
        assert_eq!(to_string(&v), r#"{"a":1,"b":["x\n\"y\"",null,true],"c":{}}"#);
        assert_eq!(
            to_string_pretty(&v),
            "{\n  \"a\": 1,\n  \"b\": [\n    \"x\\n\\\"y\\\"\",\n    null,\n    true\n  ],\n  \"c\": {}\n}"
        );
    }

    #[test]
    fn nesting_is_read_to_128_levels_and_no_further() {
        let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
        assert!(parse(&nested(128)).is_some());
        assert!(parse(&nested(130)).is_none());
        // Deep enough to exhaust the stack of a parser without a limit.
        assert!(parse(&nested(3_000_000)).is_none());
        assert!(parse(&"{\"a\":".repeat(3_000_000)).is_none());
    }

    #[test]
    fn output_parses_back() {
        let v = obj(vec![("k", s("tab\t ctl\u{1} é 한")), ("n", n(42))]);
        let back = parse(&to_string(&v)).expect("own output is valid JSON");
        assert_eq!(back, v);
        assert_eq!(as_str(get(&back, "k").unwrap()), Some("tab\t ctl\u{1} é 한"));
    }
}
