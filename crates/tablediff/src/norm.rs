//! Cell and header normalization.
//!
//! [`Normalize`] decides when two cells count as equal (key matching, change detection,
//! de-duplication). [`header_key`] decides when two header names count as the same column.

use alloc::string::String;
use alloc::vec::Vec;

/// How cells are compared. The default compares strings exactly.
///
/// Steps, in this order, each only when its flag is on:
///
/// 1. `width`: full-width ASCII `！`..`～` (U+FF01..U+FF5E) becomes ASCII, and the
///    ideographic space U+3000 becomes a space.
/// 2. `ignore_case`: every character is lowercased (`char::to_lowercase`, one character at a
///    time).
/// 3. `spaces`: leading and trailing white space is removed and every inner run of white
///    space becomes one space. White space is Unicode `White_Space` (`char::is_whitespace`):
///    tab, line breaks, space, NBSP, U+2000..U+200A, U+3000 and the rest of the property.
/// 4. `numbers`: a whole cell of the form `[+-]digits[.digits]`, where the integer digits
///    may be grouped by commas in threes (`1,234,567`), loses its commas, a leading `+`, the
///    trailing zeros of its fraction and a fraction that becomes empty; `-0` becomes `0`.
///    So `1,000` = `1000` = `+1000.00`. Leading zeros stay (`007` is not `7`: it is a code,
///    not a quantity), as does anything else (`1,00`, `1.`, `.5`, `1e3`, `₩1,000`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Normalize {
    pub spaces: bool,
    pub ignore_case: bool,
    pub numbers: bool,
    pub width: bool,
}

impl Normalize {
    /// Exact comparison.
    pub const EXACT: Normalize = Normalize { spaces: false, ignore_case: false, numbers: false, width: false };
    /// Every step on.
    pub const ALL: Normalize = Normalize { spaces: true, ignore_case: true, numbers: true, width: true };

    pub fn is_exact(&self) -> bool {
        *self == Normalize::EXACT
    }

    /// The normalized form of `s`.
    pub fn apply(&self, s: &str) -> String {
        let mut out = String::new();
        self.write(s, &mut out);
        out
    }

    /// Writes the normalized form of `s` into `out` (cleared first).
    pub fn write(&self, s: &str, out: &mut String) {
        out.clear();
        if self.is_exact() {
            out.push_str(s);
            return;
        }
        let mut pending = false;
        let mut started = false;
        for ch in s.chars() {
            // Hangul syllables have no case, width or space form: the common Korean cell
            // skips the checks.
            if ('\u{AC00}'..='\u{D7A3}').contains(&ch) {
                if pending {
                    out.push(' ');
                    pending = false;
                }
                started = true;
                out.push(ch);
                continue;
            }
            let ch = if self.width { fold_width(ch) } else { ch };
            if self.spaces && ch.is_whitespace() {
                pending = started;
                continue;
            }
            if pending {
                out.push(' ');
                pending = false;
            }
            started = true;
            if self.ignore_case {
                if ch.is_ascii() {
                    out.push(ch.to_ascii_lowercase());
                } else {
                    out.extend(ch.to_lowercase());
                }
            } else {
                out.push(ch);
            }
        }
        if self.numbers {
            if let Some(n) = canon_number(out) {
                *out = n;
            }
        }
    }

    /// Whether `x` and `y` are equal after normalization. `bx` and `by` are scratch buffers.
    pub fn eq(&self, x: &str, y: &str, bx: &mut String, by: &mut String) -> bool {
        if x == y {
            return true;
        }
        if self.is_exact() {
            return false;
        }
        self.write(x, bx);
        self.write(y, by);
        bx == by
    }
}

/// Full-width ASCII to ASCII, U+3000 to space; anything else unchanged.
pub(crate) fn fold_width(ch: char) -> char {
    match ch {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
        '\u{3000}' => ' ',
        _ => ch,
    }
}

/// The canonical number for step 4 of [`Normalize`], or `None` when `s` is not a number or
/// is already canonical.
fn canon_number(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let (neg, plus) = match b.first() {
        Some(b'-') => (true, false),
        Some(b'+') => (false, true),
        _ => (false, false),
    };
    let start = usize::from(neg || plus);
    let mut i = start;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let first = i - start;
    if first == 0 {
        return None;
    }
    let mut commas = false;
    if i < b.len() && b[i] == b',' {
        if first > 3 {
            return None;
        }
        while i < b.len() && b[i] == b',' {
            let g = i + 1;
            if g + 3 > b.len() || !b[g..g + 3].iter().all(u8::is_ascii_digit) {
                return None;
            }
            i = g + 3;
            commas = true;
        }
        if i < b.len() && b[i].is_ascii_digit() {
            return None;
        }
    }
    let int_end = i;
    let mut frac = &b[0..0];
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        i = f;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == f {
            return None;
        }
        frac = &b[f..i];
    }
    if i != b.len() {
        return None;
    }
    let full_frac = frac.len();
    while let [rest @ .., b'0'] = frac {
        frac = rest;
    }
    let int = &b[start..int_end];
    let zero = int.iter().all(|&d| d == b'0' || d == b',') && frac.is_empty();
    if !plus && !commas && frac.len() == full_frac && !(neg && zero) {
        return None;
    }
    let mut out = String::with_capacity(b.len());
    if neg && !zero {
        out.push('-');
    }
    // Only ASCII digits are copied.
    out.extend(int.iter().filter(|&&d| d != b',').map(|&d| d as char));
    if !frac.is_empty() {
        out.push('.');
        out.extend(frac.iter().map(|&d| d as char));
    }
    Some(out)
}

/// Whether a cell is empty or white space only (`char::is_whitespace`), whatever the
/// [`Normalize`] flags. Blank key cells and blank rows are judged this way.
pub fn is_blank(s: &str) -> bool {
    s.chars().all(char::is_whitespace)
}

/// The comparison form of a header name: full-width folded, lowercased, bracketed parts
/// removed (`금액(원)`, `단가 [USD]`, `수량{개}`, `날짜<yyyy>`, `비고【선택】`), and then only
/// letters and digits kept, so spaces and punctuation do not count (`E-mail` = `email`,
/// `No.` = `no`, `전화 번호` = `전화번호`, `이름*` = `이름`). When that leaves nothing (the
/// whole name is in brackets or punctuation), the letters and digits inside brackets are kept.
pub fn header_key(name: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in name.chars() {
        let ch = fold_width(ch);
        match ch {
            '(' | '[' | '{' | '<' | '【' | '〔' | '〈' | '《' | '「' | '『' => depth += 1,
            ')' | ']' | '}' | '>' | '】' | '〕' | '〉' | '》' | '」' | '』' => depth = depth.saturating_sub(1),
            _ if depth == 0 && ch.is_alphanumeric() => out.extend(ch.to_lowercase()),
            _ => {}
        }
    }
    if out.is_empty() {
        for ch in name.chars() {
            let ch = fold_width(ch);
            if ch.is_alphanumeric() {
                out.extend(ch.to_lowercase());
            }
        }
    }
    out
}

/// Appends normalized cells to a byte key, each followed by 0xFF, a byte UTF-8 never
/// contains, so different tuples never give the same bytes.
pub(crate) struct Encoder {
    pub norm: Normalize,
    buf: String,
}

impl Encoder {
    pub fn new(norm: Normalize) -> Encoder {
        Encoder { norm, buf: String::new() }
    }

    pub fn push(&mut self, out: &mut Vec<u8>, cell: &str) {
        if self.norm.is_exact() {
            out.extend_from_slice(cell.as_bytes());
        } else {
            self.norm.write(cell, &mut self.buf);
            out.extend_from_slice(self.buf.as_bytes());
        }
        out.push(0xFF);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let n = Normalize { numbers: true, ..Normalize::EXACT };
        for (a, b) in [
            ("1,000", "1000"),
            ("+1,000.00", "1000"),
            ("-0.0", "0"),
            ("-0", "0"),
            ("007", "007"),
            ("1.50", "1.5"),
            ("12,345,678.90", "12345678.9"),
            ("1,00", "1,00"),
            ("1234,567", "1234,567"),
            ("1,2345", "1,2345"),
            ("1.", "1."),
            (".5", ".5"),
            ("1e3", "1e3"),
            ("", ""),
            ("-", "-"),
            ("-1,000", "-1000"),
            ("0.000", "0"),
            ("00.10", "00.1"),
        ] {
            assert_eq!(n.apply(a), b, "{a}");
        }
    }

    #[test]
    fn spaces_case_width() {
        let n = Normalize::ALL;
        assert_eq!(n.apply("  Ａｂ\u{3000} c\t\nD  "), "ab c d");
        assert_eq!(n.apply(" １，０００ "), "1000");
        assert_eq!(Normalize { spaces: true, ..Normalize::EXACT }.apply(" a  b "), "a b");
        assert!(is_blank(" \u{3000}\t"));
        assert!(!is_blank(" x "));
    }

    #[test]
    fn headers() {
        assert_eq!(header_key("금액(원)"), "금액");
        assert_eq!(header_key("단가 [USD]"), "단가");
        assert_eq!(header_key("E-mail"), "email");
        assert_eq!(header_key("No."), "no");
        assert_eq!(header_key("전화 번호"), "전화번호");
        assert_eq!(header_key("이름*"), "이름");
        assert_eq!(header_key("ＩＤ"), "id");
        assert_eq!(header_key("(원)"), "원");
        assert_eq!(header_key("금액（원）"), "금액");
        assert_eq!(header_key("---"), "");
    }
}
