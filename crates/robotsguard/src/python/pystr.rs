//! The parts of CPython's `str` and `urllib.parse` that `urllib.robotparser`
//! uses, on strings of code points. Bytes that are not valid UTF-8 are kept
//! the way `surrogateescape` keeps them: as U+DC80..U+DCFF.

use alloc::vec::Vec;

use crate::pytables;

/// A Python `str`: code points, lone surrogates allowed.
pub type PyStr = Vec<u32>;

/// How `bytes.decode('utf-8', errors)` handles invalid input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errors {
    Strict,
    Replace,
    SurrogateEscape,
}

/// `bytes.decode('utf-8', errors)`; `None` for a strict decode error.
/// Invalid input is split into maximal subparts like CPython does: each
/// becomes one U+FFFD (`replace`) or one surrogate per byte (`surrogateescape`).
pub fn decode_utf8(b: &[u8], errors: Errors) -> Option<PyStr> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c < 0x80 {
            out.push(c as u32);
            i += 1;
            continue;
        }
        let (len, lo, hi) = match c {
            0xC2..=0xDF => (2, 0x80, 0xBF),
            0xE0 => (3, 0xA0, 0xBF),
            0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80, 0xBF),
            0xED => (3, 0x80, 0x9F),
            0xF0 => (4, 0x90, 0xBF),
            0xF1..=0xF3 => (4, 0x80, 0xBF),
            0xF4 => (4, 0x80, 0x8F),
            _ => (0, 0, 0),
        };
        // Length of the valid prefix (the maximal subpart when it falls short).
        let mut good = 1;
        if len > 0 {
            while good < len && i + good < b.len() {
                let x = b[i + good];
                let ok = if good == 1 { (lo..=hi).contains(&x) } else { (0x80..=0xBF).contains(&x) };
                if !ok {
                    break;
                }
                good += 1;
            }
        }
        if len > 0 && good == len {
            let cp = match len {
                2 => ((c as u32 & 0x1F) << 6) | (b[i + 1] as u32 & 0x3F),
                3 => ((c as u32 & 0x0F) << 12) | ((b[i + 1] as u32 & 0x3F) << 6) | (b[i + 2] as u32 & 0x3F),
                _ => {
                    ((c as u32 & 0x07) << 18)
                        | ((b[i + 1] as u32 & 0x3F) << 12)
                        | ((b[i + 2] as u32 & 0x3F) << 6)
                        | (b[i + 3] as u32 & 0x3F)
                }
            };
            out.push(cp);
            i += len;
            continue;
        }
        match errors {
            Errors::Strict => return None,
            Errors::Replace => out.push(0xFFFD),
            Errors::SurrogateEscape => {
                for &x in &b[i..i + good] {
                    out.push(0xDC00 + x as u32);
                }
            }
        }
        i += good;
    }
    Some(out)
}

/// `str.encode('utf-8', 'surrogateescape')`; `None` if a surrogate outside
/// U+DC80..U+DCFF is present (UnicodeEncodeError). With `strict`, any
/// surrogate fails.
pub fn encode_utf8(s: &[u32], errors: Errors) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if (0xD800..=0xDFFF).contains(&c) {
            if errors == Errors::SurrogateEscape && (0xDC80..=0xDCFF).contains(&c) {
                out.push((c - 0xDC00) as u8);
                continue;
            }
            return None;
        }
        let ch = char::from_u32(c)?;
        let mut buf = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    }
    Some(out)
}

/// A `&str` as a `PyStr`.
pub fn from_str(s: &str) -> PyStr {
    s.chars().map(|c| c as u32).collect()
}

/// A `PyStr` as UTF-8 bytes, surrogate escapes turned back into their bytes
/// (other lone surrogates become U+FFFD; they never occur in these models).
pub fn to_bytes(s: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if (0xDC80..=0xDCFF).contains(&c) {
            out.push((c - 0xDC00) as u8);
        } else {
            let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

fn in_ranges(c: u32, rs: &[(u32, u32)]) -> bool {
    rs.binary_search_by(|&(a, b)| {
        if b < c {
            core::cmp::Ordering::Less
        } else if a > c {
            core::cmp::Ordering::Greater
        } else {
            core::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

/// `str.isspace()` for one code point.
pub fn is_space(c: u32) -> bool {
    in_ranges(c, pytables::SPACE)
}

/// `str.strip()` with no argument.
pub fn strip(s: &[u32]) -> &[u32] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_space(s[a]) {
        a += 1;
    }
    while b > a && is_space(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

/// `str.splitlines()`.
pub fn splitlines(s: &[u32]) -> Vec<PyStr> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if pytables::LINE_BREAK.contains(&c) {
            out.push(s[start..i].to_vec());
            if c == 0x0D && i + 1 < s.len() && s[i + 1] == 0x0A {
                i += 1;
            }
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < s.len() {
        out.push(s[start..].to_vec());
    }
    out
}

fn is_case_ignorable(c: u32) -> bool {
    in_ranges(c, pytables::IGNORABLE)
}

fn is_cased(c: u32) -> bool {
    in_ranges(c, pytables::CASED)
}

/// `str.lower()`: full case mapping, with final sigma.
pub fn lower(s: &[u32]) -> PyStr {
    let mut out = Vec::with_capacity(s.len());
    for (i, &c) in s.iter().enumerate() {
        if c < 0x80 {
            out.push(if (b'A' as u32..=b'Z' as u32).contains(&c) { c + 32 } else { c });
            continue;
        }
        if c == 0x3A3 {
            // \p{cased}\p{case-ignorable}* U+03A3 !(\p{case-ignorable}* \p{cased})
            let mut j = i;
            let mut before = None;
            while j > 0 {
                j -= 1;
                if !is_case_ignorable(s[j]) {
                    before = Some(s[j]);
                    break;
                }
            }
            let mut final_sigma = before.is_some_and(is_cased);
            if final_sigma {
                let after = s[i + 1..].iter().copied().find(|&x| !is_case_ignorable(x));
                final_sigma = after.is_none_or(|x| !is_cased(x));
            }
            out.push(if final_sigma { 0x3C2 } else { 0x3C3 });
            continue;
        }
        match pytables::LOWER.binary_search_by_key(&c, |&(k, _)| k) {
            Ok(k) => out.extend(pytables::LOWER[k].1.iter().copied().filter(|&x| x != 0)),
            Err(_) => out.push(c),
        }
    }
    out
}

/// ASCII-only `str.lower()` comparison against an ASCII keyword: equal only
/// if every code point lowercases to the keyword's byte. (No non-ASCII code
/// point lowercases to a lone ASCII letter of these keywords: only U+212A
/// KELVIN SIGN maps to ASCII `k`, which none of them contains.)
pub fn lower_eq_ascii(s: &[u32], kw: &str) -> bool {
    s.len() == kw.len() && s.iter().zip(kw.bytes()).all(|(&c, k)| c < 0x80 && (c as u8).to_ascii_lowercase() == k)
}

/// `str.find(sub)`.
pub fn find(s: &[u32], sub: &[u32]) -> Option<usize> {
    if sub.is_empty() {
        return Some(0);
    }
    if sub.len() > s.len() {
        return None;
    }
    (0..=s.len() - sub.len()).find(|&i| &s[i..i + sub.len()] == sub)
}

/// `sub in s`.
pub fn contains(s: &[u32], sub: &[u32]) -> bool {
    find(s, sub).is_some()
}

/// Position of the first `c`.
pub fn find_char(s: &[u32], c: char) -> Option<usize> {
    s.iter().position(|&x| x == c as u32)
}

/// `s.partition(c)` for a one-character separator.
pub fn partition(s: &[u32], c: char) -> (&[u32], bool, &[u32]) {
    match find_char(s, c) {
        Some(i) => (&s[..i], true, &s[i + 1..]),
        None => (s, false, &[]),
    }
}

/// `str.isdigit()` / `str.isdecimal()` of a whole string (false when empty).
pub fn is_all_digits(s: &[u32], decimal_only: bool) -> bool {
    !s.is_empty() && s.iter().all(|&c| decimal_value(c).is_some() || (!decimal_only && is_digit_only(c)))
}

/// The value of a `str.isdecimal()` code point.
pub fn decimal_value(c: u32) -> Option<u32> {
    if (0x30..=0x39).contains(&c) {
        return Some(c - b'0' as u32);
    }
    let rs = pytables::DECIMAL;
    match rs.binary_search_by(|&(a, b)| {
        if b < c {
            core::cmp::Ordering::Less
        } else if a > c {
            core::cmp::Ordering::Greater
        } else {
            core::cmp::Ordering::Equal
        }
    }) {
        Ok(k) => Some((c - rs[k].0) % 10),
        Err(_) => None,
    }
}

fn is_digit_only(c: u32) -> bool {
    in_ranges(c, pytables::DIGIT_ONLY)
}

/// `int(s)` for a string that `str.isdigit()` accepted after `strip()`:
/// the decimal value as ASCII digits without leading zeros, or `None` where
/// CPython raises ValueError (a digit that is not decimal, or more than 4,300
/// digits, the default `sys.get_int_max_str_digits()`).
pub fn int_of_digits(s: &[u32]) -> Option<Vec<u8>> {
    let s = strip(s);
    if s.is_empty() || s.len() > 4300 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        let d = decimal_value(c)?;
        if out.is_empty() && d == 0 {
            continue;
        }
        out.push(b'0' + d as u8);
    }
    if out.is_empty() {
        out.push(b'0');
    }
    Some(out)
}

/// Whether a code point's NFKC form contains `/ ? # @ :`.
pub fn nfkc_netloc_bad(c: u32) -> bool {
    in_ranges(c, pytables::NFKC_NETLOC)
}

/// A string literal as code points (ASCII only).
pub fn ascii(s: &str) -> PyStr {
    s.bytes().map(|b| b as u32).collect()
}
