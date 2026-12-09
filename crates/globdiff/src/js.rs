//! JavaScript string helpers for the ports of the npm libraries.
//!
//! JavaScript strings are UTF-16 code unit sequences, and the libraries
//! index, slice and compare them per code unit. The ports keep that model
//! (`JsStr = Vec<u16>`), so a pattern with an emoji is cut where the
//! original cuts it.

use alloc::string::String;
use alloc::vec::Vec;

pub type JsStr = Vec<u16>;

pub fn w(s: &str) -> JsStr {
    s.encode_utf16().collect()
}

pub fn to_string(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

pub const fn u(c: char) -> u16 {
    c as u16
}

pub fn at(s: &[u16], i: usize) -> Option<u16> {
    s.get(i).copied()
}

pub fn is(s: &[u16], i: usize, c: char) -> bool {
    s.get(i) == Some(&(c as u16))
}

pub fn eq(s: &[u16], t: &str) -> bool {
    s.iter().copied().eq(t.encode_utf16())
}

pub fn starts_with(s: &[u16], t: &str) -> bool {
    let t: JsStr = w(t);
    s.len() >= t.len() && s[..t.len()] == t[..]
}

pub fn ends_with(s: &[u16], t: &str) -> bool {
    let t: JsStr = w(t);
    s.len() >= t.len() && s[s.len() - t.len()..] == t[..]
}

pub fn includes(s: &[u16], c: char) -> bool {
    s.contains(&(c as u16))
}

pub fn includes_str(s: &[u16], t: &[u16]) -> bool {
    index_of(s, t, 0).is_some()
}

pub fn index_of(s: &[u16], t: &[u16], from: usize) -> Option<usize> {
    if t.is_empty() {
        return Some(from.min(s.len()));
    }
    (from..=s.len().saturating_sub(t.len())).find(|&i| i + t.len() <= s.len() && s[i..i + t.len()] == t[..])
}

/// `s.lastIndexOf(c, from)` (`from` = None searches the whole string).
pub fn last_index_of(s: &[u16], c: u16, from: Option<isize>) -> Option<usize> {
    if s.is_empty() {
        return None;
    }
    let start = match from {
        None => s.len() - 1,
        Some(f) => f.clamp(0, s.len() as isize - 1) as usize,
    };
    (0..=start).rev().find(|&i| s[i] == c)
}

/// `s.slice(a)` with JavaScript's clamping.
pub fn slice_from(s: &[u16], a: usize) -> JsStr {
    s[a.min(s.len())..].to_vec()
}

/// `s.slice(a, b)` for `0 <= a`, `0 <= b`.
pub fn slice(s: &[u16], a: usize, b: usize) -> JsStr {
    let b = b.min(s.len());
    let a = a.min(b);
    s[a..b].to_vec()
}

/// `s.slice(0, -n)`: note that `-0` is `0`, so `n == 0` gives `""`.
pub fn slice_neg(s: &[u16], n: usize) -> JsStr {
    if n == 0 {
        return Vec::new();
    }
    s[..s.len().saturating_sub(n)].to_vec()
}

pub fn cat(parts: &[&[u16]]) -> JsStr {
    let mut v = Vec::new();
    for p in parts {
        v.extend_from_slice(p);
    }
    v
}

pub fn repeat(s: &[u16], n: usize) -> JsStr {
    let mut v = Vec::with_capacity(s.len() * n);
    for _ in 0..n {
        v.extend_from_slice(s);
    }
    v
}

/// `\w` without `u`: `[A-Za-z0-9_]`.
pub fn is_word(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == u('_'))
}

/// `.` without `s`: anything but a line terminator.
pub fn is_dot(c: u16) -> bool {
    !matches!(c, 0x0A | 0x0D | 0x2028 | 0x2029)
}

/// JavaScript's `String.prototype.trim` whitespace (WhiteSpace and
/// LineTerminator).
pub fn is_js_space(c: u16) -> bool {
    matches!(
        c,
        0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

pub fn trim(s: &[u16]) -> JsStr {
    let a = s.iter().position(|&c| !is_js_space(c)).unwrap_or(s.len());
    let b = s.iter().rposition(|&c| !is_js_space(c)).map_or(a, |i| i + 1);
    s[a..b.max(a)].to_vec()
}

/// Split into code points the way `for (const ch of s)` does: a surrogate
/// pair is one element, a lone surrogate is one element.
pub fn code_points(s: &[u16]) -> Vec<JsStr> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if (0xD800..0xDC00).contains(&c) && s.get(i + 1).is_some_and(|&d| (0xDC00..0xE000).contains(&d)) {
            out.push(s[i..i + 2].to_vec());
            i += 2;
        } else {
            out.push(s[i..i + 1].to_vec());
            i += 1;
        }
    }
    out
}

/// Apply a `str` case mapping to the well-formed parts of a JavaScript
/// string, keeping lone surrogates as they are (as V8 does).
fn map_case(s: &[u16], f: fn(&str) -> String) -> JsStr {
    let mut out = Vec::with_capacity(s.len());
    let mut run = String::new();
    for r in char::decode_utf16(s.iter().copied()) {
        match r {
            Ok(c) => run.push(c),
            Err(e) => {
                out.extend(f(&run).encode_utf16());
                run.clear();
                out.push(e.unpaired_surrogate());
            }
        }
    }
    out.extend(f(&run).encode_utf16());
    out
}

/// `String.prototype.toLowerCase`.
pub fn to_lower(s: &[u16]) -> JsStr {
    map_case(s, str::to_lowercase)
}

/// `String.prototype.toUpperCase`.
pub fn to_upper(s: &[u16]) -> JsStr {
    map_case(s, str::to_uppercase)
}
