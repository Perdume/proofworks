//! Writing config text the way git writes it.
//!
//! [`push_section`] and [`push_pair`] are git's `store_create_section` and
//! `write_pair` (v2.43.7 and later: values with a carriage return are quoted,
//! the fix for CVE-2025-48384). [`write_canonical`] serializes a list of
//! entries so that git reads back exactly the same list.

use alloc::vec::Vec;

use crate::Entry;
use crate::key::split3;
use crate::parse::{is_alpha, is_keychar};

/// `store_create_section`: the header for `base` (`section` or
/// `section.subsection`), followed by a line feed. Everything after the first
/// dot is the subsection; `"` and `\` in it are escaped.
pub fn push_section(out: &mut Vec<u8>, base: &[u8]) {
    match base.iter().position(|&c| c == b'.') {
        Some(dot) => {
            out.push(b'[');
            out.extend_from_slice(&base[..dot]);
            out.extend_from_slice(b" \"");
            for &c in &base[dot + 1..] {
                if c == b'"' || c == b'\\' {
                    out.push(b'\\');
                }
                out.push(c);
            }
            out.extend_from_slice(b"\"]\n");
        }
        None => {
            out.push(b'[');
            out.extend_from_slice(base);
            out.extend_from_slice(b"]\n");
        }
    }
}

/// The value as `write_pair` spells it: in double quotes when it starts or
/// ends with a space or holds `;`, `#` or CR; LF, TAB, `"` and `\` escaped.
///
/// ```
/// assert_eq!(gitconfig::write::quote_value(b"vim -f"), b"vim -f");
/// assert_eq!(gitconfig::write::quote_value(b" a;b\t"), br#"" a;b\t""#);
/// ```
pub fn quote_value(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len() + 2);
    push_value(&mut out, value);
    out
}

fn push_value(out: &mut Vec<u8>, value: &[u8]) {
    let quote = value.first() == Some(&b' ')
        || value.last() == Some(&b' ')
        || value.iter().any(|&c| c == b';' || c == b'#' || c == b'\r');
    if quote {
        out.push(b'"');
    }
    for &c in value {
        match c {
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'"' | b'\\' => {
                out.push(b'\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    if quote {
        out.push(b'"');
    }
}

/// `write_pair`: `\t<name> = <value>\n`.
pub fn push_pair(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.push(b'\t');
    out.extend_from_slice(name);
    out.extend_from_slice(b" = ");
    push_value(out, value);
    out.push(b'\n');
}

/// An entry [`write_canonical`] cannot express so that git reads it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Unrepresentable {
    /// Index of the entry.
    pub index: usize,
}

impl core::fmt::Display for Unrepresentable {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "entry {} cannot be written as git config text",
            self.index
        )
    }
}

fn valid_name(name: &[u8]) -> bool {
    !name.is_empty()
        && is_alpha(name[0])
        && name
            .iter()
            .all(|&c| is_keychar(c) && !c.is_ascii_uppercase())
}

/// Serialize entries so that git lists exactly these keys and values, in
/// this order: a header whenever the section changes, then
/// `\t<name> = <value>` lines (`\t<name>` for a variable without a value).
///
/// The output is a fixed point: parsing it gives the same entries, and
/// writing those gives the same bytes. Fails only for entries no config file
/// can produce: a variable without a section after one with a section, or a
/// name that is not lower-case `[a-z][a-z0-9-]*`, or a value or subsection
/// with a NUL or a subsection with a line feed.
pub fn write_canonical<'a, I>(entries: I) -> Result<Vec<u8>, Unrepresentable>
where
    I: IntoIterator<Item = &'a Entry>,
{
    let mut out = Vec::new();
    let mut current: Option<&[u8]> = None;
    for (index, e) in entries.into_iter().enumerate() {
        let key = e.key();
        let bad = Unrepresentable { index };
        let (_, _, name) = split3(key);
        if !valid_name(name) {
            return Err(bad);
        }
        if let Some(v) = e.value() {
            if v.contains(&0) {
                return Err(bad);
            }
        }
        let base = key.iter().rposition(|&c| c == b'.').map(|l| &key[..l]);
        match base {
            None => {
                // Only possible before the first header.
                if current.is_some() {
                    return Err(bad);
                }
            }
            Some(base) => {
                if base.is_empty() {
                    return Err(bad);
                }
                if current != Some(base) {
                    let (section, sub, _) = split3(key);
                    if !section
                        .iter()
                        .all(|&c| is_keychar(c) && !c.is_ascii_uppercase())
                    {
                        return Err(bad);
                    }
                    if let Some(sub) = sub {
                        if sub.contains(&b'\n') || sub.contains(&0) {
                            return Err(bad);
                        }
                    }
                    push_section(&mut out, base);
                    current = Some(base);
                }
            }
        }
        match e.value() {
            Some(v) => push_pair(&mut out, name, v),
            None => {
                out.push(b'\t');
                out.extend_from_slice(name);
                out.push(b'\n');
            }
        }
    }
    Ok(out)
}
