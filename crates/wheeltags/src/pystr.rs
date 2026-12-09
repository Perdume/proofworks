//! The handful of CPython 3.13 string predicates packaging relies on, so that
//! a file name with non-ASCII characters is accepted or rejected exactly as
//! `packaging` does. Tables: `unicode.rs`, generated from CPython by
//! research/wheeltags/gen.py.

use alloc::string::String;

use crate::unicode;

fn in_ranges(c: char, table: &[(u32, u32)]) -> bool {
    let c = c as u32;
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                core::cmp::Ordering::Less
            } else if lo > c {
                core::cmp::Ordering::Greater
            } else {
                core::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `str.isalnum()` for one character.
pub(crate) fn is_alnum(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    in_ranges(c, unicode::ALNUM)
}

/// `str.isdecimal()` for one character (what `\d` matches in a `str` pattern).
pub(crate) fn is_decimal(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    in_ranges(c, unicode::DECIMAL)
}

/// `str.isspace()` for one character (what `\s` matches in a `str` pattern).
pub(crate) fn is_space(c: char) -> bool {
    unicode::SPACE.binary_search(&(c as u32)).is_ok()
}

/// `str.isidentifier()`.
pub(crate) fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        None => false,
        Some(first) => {
            let start = if first.is_ascii() {
                first.is_ascii_alphabetic() || first == '_'
            } else {
                in_ranges(first, unicode::ID_START)
            };
            start
                && chars.all(|c| {
                    if c.is_ascii() {
                        c.is_ascii_alphanumeric() || c == '_'
                    } else {
                        in_ranges(c, unicode::ID_CONTINUE)
                    }
                })
        }
    }
}

/// `str.lower()`.
pub(crate) fn lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        let code = c as u32;
        if let Ok(i) = unicode::LOWER.binary_search_by_key(&code, |&(from, _)| from) {
            out.push(char::from_u32(unicode::LOWER[i].1).unwrap_or(c));
        } else if let Some(&(_, multi)) =
            unicode::LOWER_MULTI.iter().find(|&&(from, _)| from == code)
        {
            out.push_str(multi);
        } else {
            out.push(c);
        }
    }
    out
}

/// The value of a run of `str.isdecimal()` characters, as `int()` reads it,
/// as a decimal string without leading zeros (`"0"` for zero). Unicode
/// decimal digits come in aligned blocks of ten, zero first.
pub(crate) fn decimal_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let d = if c.is_ascii_digit() {
            c as u32 - '0' as u32
        } else {
            let code = c as u32;
            let block = unicode::DECIMAL
                .iter()
                .find(|&&(lo, hi)| lo <= code && code <= hi);
            match block {
                Some(&(lo, _)) => (code - lo) % 10,
                None => 0,
            }
        };
        if out.is_empty() && d == 0 {
            continue;
        }
        out.push(char::from_digit(d, 10).unwrap_or('0'));
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

/// Compare two decimal strings without leading zeros by numeric value.
pub(crate) fn cmp_decimal(a: &str, b: &str) -> core::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates() {
        assert!(is_identifier("cp312"));
        assert!(is_identifier("_"));
        assert!(!is_identifier("3py"));
        assert!(!is_identifier(""));
        assert!(is_identifier("p\u{fd}3"));
        assert!(is_alnum('\u{e9}'));
        assert!(!is_alnum('\u{200b}'));
        assert!(is_space('\u{1c}'));
        assert!(is_space('\u{3000}'));
        assert!(!is_space('\u{200b}'));
        assert!(is_decimal('\u{661}'));
        assert!(!is_decimal('\u{b2}'));
        assert_eq!(lower("ABC\u{130}"), "abci\u{307}");
        assert_eq!(decimal_value("\u{661}\u{660}"), "10");
        assert_eq!(decimal_value("007"), "7");
        assert_eq!(decimal_value("000"), "0");
    }
}
