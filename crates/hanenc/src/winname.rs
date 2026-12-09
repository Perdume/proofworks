//! What Windows refuses in a file or folder name, and a rewrite it accepts.
//!
//! Rules from Microsoft's "Naming Files, Paths, and Namespaces": the characters
//! `< > : " / \ | ? *` and U+0000..U+001F are reserved; `CON`, `PRN`, `AUX`, `NUL`, `COM0`..`COM9`,
//! `COM¹`..`COM³`, `LPT0`..`LPT9`, `LPT¹`..`LPT³` are device names, also with an extension
//! (`NUL.txt`); a name must not end in a space or a period; a component is at most 255 UTF-16
//! code units. These checks apply to one path component (a name, not a path).

use alloc::string::String;
use alloc::vec::Vec;

/// One reason Windows would refuse or alter a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Problem {
    /// The name is empty.
    Empty,
    /// `.` or `..`.
    DotName,
    /// One of `< > : " / \ | ? *`.
    ForbiddenChar(char),
    /// U+0000..=U+001F.
    ControlChar(char),
    /// A device name such as `CON` or `nul.txt`.
    Reserved,
    /// Ends in a space or a period (Windows silently drops them).
    TrailingDotOrSpace,
    /// Longer than 255 UTF-16 code units (the count is attached).
    TooLong(usize),
}

/// A problem and the byte offset it is at (for characters).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Issue {
    /// What is wrong.
    pub problem: Problem,
    /// Byte offset of the character, for [`Problem::ForbiddenChar`] and [`Problem::ControlChar`].
    pub offset: Option<usize>,
}

/// Longest name component, in UTF-16 code units.
pub const MAX_UNITS: usize = 255;

const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Whether the part before the first `.` (spaces trimmed) is a device name.
pub fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper: String = stem.chars().map(|c| c.to_ascii_uppercase()).collect();
    match upper.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let (head, tail) = match upper.char_indices().nth(3) {
                Some((i, _)) => upper.split_at(i),
                None => return false,
            };
            (head == "COM" || head == "LPT")
                && matches!(tail, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        }
    }
}

/// Every problem with `name` as a Windows file or folder name; empty if it is safe.
pub fn check(name: &str) -> Vec<Issue> {
    let mut out = Vec::new();
    let whole = |problem| Issue { problem, offset: None };
    if name.is_empty() {
        out.push(whole(Problem::Empty));
        return out;
    }
    if name == "." || name == ".." {
        out.push(whole(Problem::DotName));
        return out;
    }
    for (i, c) in name.char_indices() {
        if FORBIDDEN.contains(&c) {
            out.push(Issue { problem: Problem::ForbiddenChar(c), offset: Some(i) });
        } else if (c as u32) < 0x20 {
            out.push(Issue { problem: Problem::ControlChar(c), offset: Some(i) });
        }
    }
    if is_reserved(name) {
        out.push(whole(Problem::Reserved));
    }
    if name.ends_with(' ') || name.ends_with('.') {
        out.push(whole(Problem::TrailingDotOrSpace));
    }
    let units = name.encode_utf16().count();
    if units > MAX_UNITS {
        out.push(whole(Problem::TooLong(units)));
    }
    out
}

/// Whether Windows accepts `name` unchanged.
pub fn is_safe(name: &str) -> bool {
    check(name).is_empty()
}

/// How [`sanitize`] replaces a forbidden character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Replacement {
    /// `_` for every forbidden or control character.
    Underscore,
    /// The full-width look-alike (`：` for `:`, `？` for `?`, …); `_` for control characters.
    FullWidth,
}

fn full_width(c: char) -> char {
    char::from_u32(c as u32 - 0x21 + 0xFF01).unwrap_or('_')
}

/// A name Windows accepts, as close to `name` as possible: forbidden characters replaced,
/// trailing spaces and periods removed, device names prefixed with `_`, and over-long names
/// shortened before the extension. `sanitize(x) == x` when [`is_safe`]`(x)`.
pub fn sanitize(name: &str, replacement: Replacement) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(&c) {
                match replacement {
                    Replacement::Underscore => '_',
                    Replacement::FullWidth => full_width(c),
                }
            } else if (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();
    while s.ends_with(' ') || s.ends_with('.') {
        s.pop();
    }
    if s.is_empty() {
        s.push('_');
    }
    if is_reserved(&s) {
        s.insert(0, '_');
    }
    if s.encode_utf16().count() > MAX_UNITS {
        let (stem, ext) = match s.rfind('.') {
            Some(i) if i > 0 && s.len() - i <= 16 => (&s[..i], &s[i..]),
            _ => (s.as_str(), ""),
        };
        let budget = MAX_UNITS - ext.encode_utf16().count();
        let mut out = String::new();
        let mut used = 0;
        for c in stem.chars() {
            if used + c.len_utf16() > budget {
                break;
            }
            used += c.len_utf16();
            out.push(c);
        }
        while out.ends_with(' ') || out.ends_with('.') {
            out.pop();
        }
        out.push_str(ext);
        s = out;
    }
    s
}
