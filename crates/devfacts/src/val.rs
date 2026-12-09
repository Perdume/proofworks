//! Small helpers shared by every tool module: building JSON results and
//! reading tool arguments. Arguments have already passed the tool's
//! `inputSchema` when a handler runs, so the getters only convert.

use mcpserve::Json;

/// A JSON object from `(key, value)` pairs, in the order given.
pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A JSON array.
pub fn arr(items: Vec<Json>) -> Json {
    Json::Array(items)
}

/// A JSON string.
pub fn s(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

/// A JSON number from a count, index or line number.
pub fn n(value: usize) -> Json {
    Json::Number(value as f64)
}

/// A JSON boolean.
pub fn b(value: bool) -> Json {
    Json::Bool(value)
}

/// `null`.
pub fn null() -> Json {
    Json::Null
}

/// A string, or `null` when absent.
pub fn opt_s(value: Option<impl Into<String>>) -> Json {
    value.map_or(Json::Null, |v| Json::String(v.into()))
}

/// The value of `key` in an object.
pub fn get<'a>(args: &'a Json, key: &str) -> Option<&'a Json> {
    match args {
        Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// A string argument.
pub fn get_str<'a>(args: &'a Json, key: &str) -> Option<&'a str> {
    match get(args, key) {
        Some(Json::String(v)) => Some(v),
        _ => None,
    }
}

/// A boolean argument.
pub fn get_bool(args: &Json, key: &str) -> Option<bool> {
    match get(args, key) {
        Some(Json::Bool(v)) => Some(*v),
        _ => None,
    }
}

/// A non-negative whole-number argument.
pub fn get_usize(args: &Json, key: &str) -> Option<usize> {
    match get(args, key) {
        Some(Json::Number(x)) if *x >= 0.0 && x.fract() == 0.0 && *x <= 1e15 => Some(*x as usize),
        _ => None,
    }
}

/// An array argument.
pub fn get_array<'a>(args: &'a Json, key: &str) -> &'a [Json] {
    match get(args, key) {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

/// An array-of-strings argument (non-strings are skipped; the schema rejects them).
pub fn get_strings<'a>(args: &'a Json, key: &str) -> Vec<&'a str> {
    get_array(args, key)
        .iter()
        .filter_map(|v| match v {
            Json::String(s) => Some(s.as_str()),
            _ => None,
        })
        .collect()
}

/// `count` followed by the noun, singular or plural: `1 path`, `3 paths`.
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}
