//! npm `cookie`: 0.7.2 `parse` (what Express gets through cookie-parser) and
//! 2.0.2 `parseCookie`. Node gives JavaScript the header as a Latin-1 string.
//!
//! Both take the first value of a repeated name and percent-decode values with
//! `decodeURIComponent` when they contain `%` (keeping the raw value when it
//! throws). 0.7.2 also strips one pair of surrounding double quotes and stores
//! into a plain object, where the key `__proto__` is lost. The result is a
//! JavaScript object, so its keys come out in JavaScript order: integer-like
//! keys first, ascending, then the others in insertion order.

use super::{Pair, hexval, push_char};
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Version {
    V07,
    V2,
}

fn is_sp(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// ECMAScript decodeURIComponent on a Latin-1 string; `None` for URIError.
fn decode_uri_component(s: &[u8]) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let byte_at = |i: usize| -> Option<u8> {
        if s.get(i) != Some(&b'%') {
            return None;
        }
        Some(hexval(*s.get(i + 1)?)? << 4 | hexval(*s.get(i + 2)?)?)
    };
    while i < s.len() {
        if s[i] != b'%' {
            out.push(char::from(s[i]));
            i += 1;
            continue;
        }
        let b = byte_at(i)?;
        i += 3;
        if b < 0x80 {
            out.push(char::from(b));
            continue;
        }
        let n = b.leading_ones() as usize;
        if n == 1 || n > 4 {
            return None;
        }
        let mut octets = [b, 0, 0, 0];
        for o in octets.iter_mut().take(n).skip(1) {
            let c = byte_at(i)?;
            if c & 0xC0 != 0x80 {
                return None;
            }
            *o = c;
            i += 3;
        }
        // Rejects overlong forms, surrogates and values above U+10FFFF, as the
        // spec's "valid UTF-8 encoding of a Unicode code point" does.
        let ch = core::str::from_utf8(&octets[..n]).ok()?.chars().next()?;
        out.push(ch);
    }
    Some(out)
}

fn decode(v: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len());
    if v.contains(&b'%') {
        if let Some(s) = decode_uri_component(v) {
            for c in s.chars() {
                push_char(&mut out, c);
            }
            return out;
        }
    }
    v.to_vec()
}

/// An array index: "0", or digits without a leading zero, below 2^32 - 1.
fn is_array_index(k: &[u8]) -> Option<u64> {
    if k.is_empty() || k.len() > 10 || !k.iter().all(u8::is_ascii_digit) || (k.len() > 1 && k[0] == b'0') {
        return None;
    }
    let n = k.iter().fold(0u64, |a, &d| a * 10 + u64::from(d - b'0'));
    (n < 0xFFFF_FFFF).then_some(n)
}

fn index_of(s: &[u8], c: u8, from: usize) -> Option<usize> {
    s.get(from..)?.iter().position(|&b| b == c).map(|i| from + i)
}

pub(super) fn parse(s: &[u8], v: Version) -> Vec<Pair> {
    let mut obj: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let len = s.len();
    if len < 2 {
        return Vec::new();
    }
    let mut index = 0;
    loop {
        let Some(eq) = index_of(s, b'=', index) else { break };
        let end = index_of(s, b';', index).unwrap_or(len);
        if eq > end {
            // Backtrack on the prior semicolon.
            index = s[..eq].iter().rposition(|&b| b == b';').map_or(0, |i| i + 1);
            if index >= len {
                break;
            }
            continue;
        }
        let (key, val) = match v {
            Version::V07 => {
                // startIndex / endIndex.
                let mut ks = index;
                while ks < eq && is_sp(s[ks]) {
                    ks += 1;
                }
                let mut ke = eq;
                while ke > ks && is_sp(s[ke - 1]) {
                    ke -= 1;
                }
                let mut vs = eq + 1;
                while vs < end && is_sp(s[vs]) {
                    vs += 1;
                }
                let mut ve = end;
                while ve > vs && is_sp(s[ve - 1]) {
                    ve -= 1;
                }
                if s.get(vs) == Some(&b'"') && ve > 0 && s.get(ve - 1) == Some(&b'"') {
                    vs += 1;
                    ve = ve.saturating_sub(1);
                }
                let val = if vs < ve { &s[vs..ve] } else { &s[..0] };
                (&s[ks..ke], val)
            }
            Version::V2 => (trim_sp(&s[index..eq]), trim_sp(&s[eq + 1..end])),
        };
        let skip = v == Version::V07 && key == b"__proto__";
        if !skip && !obj.iter().any(|(k, _)| k == key) {
            obj.push((key.to_vec(), decode(val)));
        }
        index = end + 1;
        if index >= len {
            break;
        }
    }
    // Object.entries order.
    let mut ints: Vec<(u64, usize)> =
        obj.iter().enumerate().filter_map(|(i, (k, _))| is_array_index(k).map(|n| (n, i))).collect();
    ints.sort();
    let mut out: Vec<Pair> = Vec::with_capacity(obj.len());
    for &(_, i) in &ints {
        out.push((obj[i].0.clone(), Some(obj[i].1.clone())));
    }
    for (k, val) in &obj {
        if is_array_index(k).is_none() {
            out.push((k.clone(), Some(val.clone())));
        }
    }
    out
}

fn trim_sp(s: &[u8]) -> &[u8] {
    let a = s.iter().position(|&b| !is_sp(b)).unwrap_or(s.len());
    let e = s.iter().rposition(|&b| !is_sp(b)).map_or(a, |i| i + 1);
    &s[a..e]
}
