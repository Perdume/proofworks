//! Go `strings.TrimSpace` on raw bytes.

/// UTF-8 encodings of the non-ASCII code points for which Go's
/// `unicode.IsSpace` is true (Latin-1 NEL and NBSP, then `White_Space`).
const WIDE_SPACES: [&[u8]; 18] = [
    b"\xC2\x85",
    b"\xC2\xA0",
    b"\xE1\x9A\x80",
    b"\xE2\x80\x80",
    b"\xE2\x80\x81",
    b"\xE2\x80\x82",
    b"\xE2\x80\x83",
    b"\xE2\x80\x84",
    b"\xE2\x80\x85",
    b"\xE2\x80\x86",
    b"\xE2\x80\x87",
    b"\xE2\x80\x88",
    b"\xE2\x80\x89",
    b"\xE2\x80\x8A",
    b"\xE2\x80\xA8",
    b"\xE2\x80\xA9",
    b"\xE2\x80\xAF",
    b"\xE2\x81\x9F",
];
const IDEOGRAPHIC_SPACE: &[u8] = b"\xE3\x80\x80";

fn is_ascii_space(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

fn leading_space_len(s: &[u8]) -> usize {
    if let Some(&c) = s.first() {
        if is_ascii_space(c) {
            return 1;
        }
    }
    WIDE_SPACES.iter().chain(core::iter::once(&IDEOGRAPHIC_SPACE)).find(|w| s.starts_with(w)).map_or(0, |w| w.len())
}

fn trailing_space_len(s: &[u8]) -> usize {
    if let Some(&c) = s.last() {
        if is_ascii_space(c) {
            return 1;
        }
    }
    // A valid encoding at the end is exactly what Go's DecodeLastRune finds,
    // because the lead byte is the first rune-start byte scanning backwards.
    WIDE_SPACES.iter().chain(core::iter::once(&IDEOGRAPHIC_SPACE)).find(|w| s.ends_with(w)).map_or(0, |w| w.len())
}

/// `strings.TrimSpace`: invalid UTF-8 is never space and stops trimming.
pub(crate) fn go_trim_space(mut s: &[u8]) -> &[u8] {
    loop {
        let n = leading_space_len(s);
        if n == 0 {
            break;
        }
        s = &s[n..];
    }
    loop {
        let n = trailing_space_len(s);
        if n == 0 {
            break;
        }
        s = &s[..s.len() - n];
    }
    s
}
