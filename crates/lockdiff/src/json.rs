//! Reading lockfile JSON the way `JSON.parse` does, on top of `jsonguard`'s
//! strict, duplicate-preserving parser.
//!
//! `JSON.parse` keeps the **last** value of a repeated key, at the position of
//! the **first** one. [`get`] and [`members`] do the same; [`duplicates`]
//! reports every repeated key so a reader can see what a diff view hides.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub use jsonguard::Value;

use crate::ParseError;

/// Parse a lockfile the way npm reads one: invalid UTF-8 becomes U+FFFD
/// (Node's `fs.readFile(…, 'utf8')`), one leading BOM is dropped
/// (`parse-conflict-json`), then strict JSON.
pub fn parse(bytes: &[u8]) -> Result<Value, ParseError> {
    let text = String::from_utf8_lossy(bytes);
    let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if has_conflict_markers(body) {
        return Err(ParseError {
            offset: None,
            message: String::from(
                "the file contains merge conflict markers (<<<<<<< ======= >>>>>>>); npm would merge both sides, \
                 lockdiff needs the resolved file",
            ),
        });
    }
    let bom = text.len() - body.len();
    jsonguard::parse(body.as_bytes()).map_err(|e| ParseError {
        offset: Some(source_offset(bytes, e.pos + bom)),
        message: format!("not valid JSON ({:?})", e.kind),
    })
}

/// Maps an offset in the lossy UTF-8 text back to the input bytes: each
/// invalid sequence became one 3-byte U+FFFD.
fn source_offset(bytes: &[u8], text_offset: usize) -> usize {
    let (mut src, mut out) = (0, 0);
    for chunk in bytes.utf8_chunks() {
        let valid = chunk.valid().len();
        if text_offset < out + valid {
            return src + (text_offset - out);
        }
        src += valid;
        out += valid;
        let invalid = chunk.invalid().len();
        if invalid > 0 {
            if text_offset < out + 3 {
                return src;
            }
            src += invalid;
            out += 3;
        }
    }
    src.min(bytes.len())
}

/// `parse-conflict-json` treats a file as a merge conflict when it has runs of
/// seven or more `<`, `=` and `>` anywhere.
fn has_conflict_markers(s: &str) -> bool {
    fn run(s: &str, c: u8) -> bool {
        let mut n = 0;
        for &b in s.as_bytes() {
            if b == c {
                n += 1;
                if n >= 7 {
                    return true;
                }
            } else {
                n = 0;
            }
        }
        false
    }
    run(s, b'<') && run(s, b'=') && run(s, b'>')
}

pub fn key_eq(k: &[u16], s: &str) -> bool {
    let mut it = k.iter();
    for u in s.encode_utf16() {
        if it.next() != Some(&u) {
            return false;
        }
    }
    it.next().is_none()
}

pub fn utf16(units: &[u16]) -> String {
    jsonguard::to_string_lossy(units)
}

/// The value of `key` in an object (the last one, as `JSON.parse` keeps).
pub fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.iter().rev().find(|(k, _)| key_eq(k, key)).map(|(_, v)| v),
        _ => None,
    }
}

/// An object's members as `JSON.parse` sees them: one per key, in first-seen
/// order, carrying the last value.
pub fn members(v: &Value) -> Vec<(String, &Value)> {
    let Value::Object(m) = v else {
        return Vec::new();
    };
    let mut out: Vec<(String, &Value)> = Vec::with_capacity(m.len());
    // Index of each key in `out`, kept sorted for O(log n) lookups.
    let mut index: Vec<(String, usize)> = Vec::with_capacity(m.len());
    for (k, val) in m {
        let key = utf16(k);
        match index.binary_search_by(|(x, _)| x.as_str().cmp(key.as_str())) {
            Ok(i) => out[index[i].1].1 = val,
            Err(i) => {
                index.insert(i, (key.clone(), out.len()));
                out.push((key, val));
            }
        }
    }
    out
}

/// A string value, or `None` for any other type.
pub fn string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(utf16(s)),
        _ => None,
    }
}

/// JavaScript truthiness (`!!value`).
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => {
            let x: f64 = n.raw.parse().unwrap_or(f64::NAN);
            x != 0.0 && !x.is_nan()
        }
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// A number value as `f64`.
pub fn number(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.raw.parse().ok(),
        _ => None,
    }
}

/// Every object key that occurs more than once, as `(json path, key)`.
/// Stops after `limit` findings.
pub fn duplicates(v: &Value, limit: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut path = String::new();
    walk(v, &mut path, &mut out, limit);
    out
}

fn walk(v: &Value, path: &mut String, out: &mut Vec<(String, String)>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&Vec<u16>> = m.iter().map(|(k, _)| k).collect();
            keys.sort();
            let mut i = 1;
            while i < keys.len() {
                if keys[i] == keys[i - 1] && (i < 2 || keys[i - 2] != keys[i]) {
                    if out.len() >= limit {
                        return;
                    }
                    out.push((path.clone(), utf16(keys[i])));
                }
                i += 1;
            }
            for (k, child) in m {
                if matches!(child, Value::Object(_) | Value::Array(_)) {
                    let len = path.len();
                    push_key(path, &utf16(k));
                    walk(child, path, out, limit);
                    path.truncate(len);
                }
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                if matches!(child, Value::Object(_) | Value::Array(_)) {
                    let len = path.len();
                    path.push_str(&format!("[{i}]"));
                    walk(child, path, out, limit);
                    path.truncate(len);
                }
            }
        }
        _ => {}
    }
}

/// Append `key` to a JSON path: `.name` for identifiers, `["…"]` otherwise.
pub fn push_key(path: &mut String, key: &str) {
    let ident = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        && !key.as_bytes()[0].is_ascii_digit();
    if ident {
        if !path.is_empty() {
            path.push('.');
        }
        path.push_str(key);
    } else {
        path.push_str("[\"");
        for c in key.chars() {
            match c {
                '"' => path.push_str("\\\""),
                '\\' => path.push_str("\\\\"),
                c if (c as u32) < 0x20 => path.push_str(&format!("\\u{:04x}", c as u32)),
                c => path.push(c),
            }
        }
        path.push_str("\"]");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_offsets_point_into_the_input() {
        // "\xff" is one invalid byte (three in the lossy text); the error is at "x"
        let e = parse(b"[\"\xff\xff\", x]").unwrap_err();
        assert_eq!(e.offset, Some(7));
        let e = parse(b"\xef\xbb\xbf[1,]").unwrap_err();
        assert_eq!(e.offset, Some(6));
        let e = parse(b"[1,").unwrap_err();
        assert!(e.offset.unwrap() <= 3);
    }
}
