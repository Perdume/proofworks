//! The few JavaScript value semantics the yarn and pnpm readers depend on,
//! over [`Yaml`] values: property lookup, `String(v)`, truthiness, strict
//! equality, `Object.entries` order and `Number(string)`.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::yaml::Yaml;

/// `obj?.[key]` on a parsed value: a mapping's value, an array element or a
/// string's character; `None` is `undefined`.
pub(crate) fn prop<'a>(v: Option<&'a Yaml>, key: &str) -> Option<&'a Yaml> {
    match v? {
        Yaml::Map(_) => v?.get(key),
        Yaml::Seq(items) => array_index(key).and_then(|i| items.get(i)),
        _ => None,
    }
}

/// [`prop`] lookups on one value, indexed when it is a mapping (a lockfile's
/// `packages` can hold tens of thousands of keys).
pub(crate) struct Props<'a> {
    value: Option<&'a Yaml>,
    index: BTreeMap<&'a str, &'a Yaml>,
}

impl<'a> Props<'a> {
    pub(crate) fn new(value: Option<&'a Yaml>) -> Self {
        let mut index = BTreeMap::new();
        if let Some(Yaml::Map(m)) = value {
            // the last value of a repeated key, as [`Yaml::get`]
            for (k, v) in m {
                index.insert(k.as_str(), v);
            }
        }
        Props { value, index }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&'a Yaml> {
        match self.value {
            Some(Yaml::Map(_)) => self.index.get(key).copied(),
            v => prop(v, key),
        }
    }
}

/// A canonical array index (`0`, `1`, ... without leading zeros).
pub(crate) fn array_index(key: &str) -> Option<usize> {
    if key.is_empty()
        || (key.len() > 1 && key.starts_with('0'))
        || !key.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    if n >= u32::MAX as u64 {
        return None;
    }
    Some(n as usize)
}

/// `String(v)`; `undefined` is `"undefined"`.
pub(crate) fn string(v: Option<&Yaml>) -> String {
    match v {
        None => String::from("undefined"),
        Some(Yaml::Null) => String::from("null"),
        Some(Yaml::Bool(b)) => String::from(if *b { "true" } else { "false" }),
        Some(Yaml::Num(s)) | Some(Yaml::Str(s)) => s.clone(),
        Some(Yaml::Seq(items)) => {
            // Array.prototype.join: null and undefined become ""
            let mut out = String::new();
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if !matches!(it, Yaml::Null) {
                    out.push_str(&string(Some(it)));
                }
            }
            out
        }
        Some(Yaml::Map(_)) => String::from("[object Object]"),
    }
}

/// `v == null`
pub(crate) fn nullish(v: Option<&Yaml>) -> bool {
    matches!(v, None | Some(Yaml::Null))
}

/// `!!v`
pub(crate) fn truthy(v: Option<&Yaml>) -> bool {
    match v {
        None | Some(Yaml::Null) => false,
        Some(Yaml::Bool(b)) => *b,
        Some(Yaml::Num(s)) => s != "0" && s != "NaN",
        Some(Yaml::Str(s)) => !s.is_empty(),
        Some(Yaml::Seq(_)) | Some(Yaml::Map(_)) => true,
    }
}

/// `typeof v === "string"`
pub(crate) fn str(v: Option<&Yaml>) -> Option<&str> {
    match v {
        Some(Yaml::Str(s)) => Some(s),
        _ => None,
    }
}

/// `a === b` for values read from one document (two collections are never
/// the same object).
pub(crate) fn strict_eq(a: Option<&Yaml>, b: Option<&Yaml>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Yaml::Null), Some(Yaml::Null)) => true,
        (Some(Yaml::Bool(x)), Some(Yaml::Bool(y))) => x == y,
        (Some(Yaml::Num(x)), Some(Yaml::Num(y))) => x == y && x != "NaN",
        (Some(Yaml::Str(x)), Some(Yaml::Str(y))) => x == y,
        _ => false,
    }
}

/// `typeof v === "object" && v !== null`, or a function-free stand-in.
pub(crate) fn is_object(v: Option<&Yaml>) -> bool {
    matches!(v, Some(Yaml::Map(_)) | Some(Yaml::Seq(_)))
}

/// `Object.entries(v)` (also `Object.keys`): integer-like keys first in
/// ascending order, then the rest in insertion order; arrays and strings by
/// index. `null`/`undefined` are the caller's error.
pub(crate) fn entries(v: &Yaml) -> Vec<(String, Yaml)> {
    match v {
        Yaml::Map(_) => {
            let mut ints: Vec<(u32, String, Yaml)> = Vec::new();
            let mut rest: Vec<(String, Yaml)> = Vec::new();
            for (k, val) in v.entries() {
                match array_index(k) {
                    Some(i) => ints.push((i as u32, k.to_string(), val.clone())),
                    None => rest.push((k.to_string(), val.clone())),
                }
            }
            ints.sort_by_key(|e| e.0);
            ints.into_iter()
                .map(|(_, k, v)| (k, v))
                .chain(rest)
                .collect()
        }
        Yaml::Seq(items) => items
            .iter()
            .enumerate()
            .map(|(i, it)| (i.to_string(), it.clone()))
            .collect(),
        Yaml::Str(s) => s
            .encode_utf16()
            .enumerate()
            .map(|(i, u)| {
                let c = char::from_u32(u as u32)
                    .map(String::from)
                    .unwrap_or_else(|| String::from("\u{fffd}"));
                (i.to_string(), Yaml::Str(c))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// JavaScript `Number(s)` for a string.
pub(crate) fn number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    let (neg, body) = match t.as_bytes()[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    let radix = |p: &str, r: u32| -> f64 {
        if p.is_empty() || !p.chars().all(|c| c.is_digit(r)) {
            return f64::NAN;
        }
        p.chars()
            .fold(0f64, |a, c| a * r as f64 + c.to_digit(r).unwrap() as f64)
    };
    if body.len() != t.len() || !body.starts_with('0') || body.len() < 2 {
        // signs are not allowed with 0x/0o/0b
    } else {
        match &body[..2] {
            "0x" | "0X" => return radix(&body[2..], 16),
            "0o" | "0O" => return radix(&body[2..], 8),
            "0b" | "0B" => return radix(&body[2..], 2),
            _ => {}
        }
    }
    let v = if body == "Infinity" {
        f64::INFINITY
    } else {
        let b = body.as_bytes();
        let mut i = 0;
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
            return f64::NAN;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                i += 1;
            }
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == s {
                return f64::NAN;
            }
        }
        if i != b.len() {
            return f64::NAN;
        }
        let mut txt = String::from(body);
        if txt.starts_with('.') {
            txt.insert(0, '0');
        }
        txt.replace(".e", ".0e")
            .replace(".E", ".0E")
            .parse::<f64>()
            .unwrap_or(f64::NAN)
    };
    if neg { -v } else { v }
}

/// node-semver `valid(v)` (strict): a version string of at most 256 characters.
pub(crate) fn semver_valid(v: &str) -> bool {
    v.encode_utf16().count() <= 256 && verdiff::parse(v).is_some()
}

/// node-semver `new SemVer(v).major`, or `None` where it throws.
pub(crate) fn semver_major(v: &str) -> Option<u64> {
    if v.encode_utf16().count() > 256 {
        return None;
    }
    verdiff::parse(v).map(|s| s.major)
}

/// `comver-to-semver`: `9` is `9.0.0`, `9.1` is `9.1.0`.
pub(crate) fn comver_to_semver(c: &str) -> String {
    if c.contains('.') {
        alloc::format!("{c}.0")
    } else {
        alloc::format!("{c}.0.0")
    }
}
