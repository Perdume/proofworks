//! Upload filenames: is a client-supplied filename safe to use as one path
//! component, and what is the safe name to store it under?
//!
//! Parsers disagree on filenames (rule F02): Go, Django, busboy, Rack and PHP
//! strip everything up to the last separator, while Starlette, Werkzeug,
//! undici and multer hand `../../etc/passwd` to the application unchanged. An
//! application that joins the filename to an upload directory must not rely
//! on its parser for that. [`check`] says whether a name can be used as is;
//! [`sanitize`] derives a name that can.

use alloc::string::String;
use core::fmt;

/// Why a filename cannot be used as one path component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsafe {
    /// Empty.
    Empty,
    /// Contains `/` or `\`: a path, not a name (traversal with `..`).
    Separator,
    /// `.` or `..`.
    DotName,
    /// A C0 / C1 control character or DEL (NUL truncates in C APIs).
    Control,
    /// A character that is not printable (format characters, unassigned or
    /// private-use code points, separators other than space).
    Unprintable,
    /// `:`: a drive (`C:x`) or an NTFS alternate data stream (`a.txt:x`).
    Colon,
    /// `<`, `>`, `"`, `|`, `?` or `*`: invalid in Windows names.
    WindowsInvalid,
    /// A Windows device name (`CON`, `nul.txt`, `COM1`, ...).
    Reserved,
    /// Ends with `.` or space, which Windows strips (`a.php.` is `a.php`).
    TrailingDotOrSpace,
    /// Longer than 255 bytes.
    TooLong,
}

impl fmt::Display for Unsafe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unsafe::Empty => "empty",
            Unsafe::Separator => "path separator",
            Unsafe::DotName => "`.` or `..`",
            Unsafe::Control => "control character",
            Unsafe::Unprintable => "non-printable character",
            Unsafe::Colon => "`:` (drive or alternate data stream)",
            Unsafe::WindowsInvalid => "character invalid on Windows",
            Unsafe::Reserved => "Windows device name",
            Unsafe::TrailingDotOrSpace => "trailing dot or space",
            Unsafe::TooLong => "longer than 255 bytes",
        })
    }
}

/// Whether `c` is printable in the sense of Python's `str.isprintable`, which
/// Django uses to delete characters from filenames. Without Unicode tables
/// this is conservative: ASCII graphic characters and space, plus a list of
/// fully assigned ranges of letters and symbols (Latin, Cyrillic, Hangul,
/// kana, CJK ideographs, fullwidth forms). Everything else counts as not
/// printable.
pub const fn printable(c: char) -> bool {
    let c = c as u32;
    matches!(c,
        0x20..=0x7e
        | 0xa1..=0xac | 0xae..=0x24f     // Latin-1 supplement (minus SHY) .. Latin Extended-B
        | 0x400..=0x4ff                  // Cyrillic
        | 0x1100..=0x11ff                // Hangul Jamo
        | 0x3001..=0x303f                // CJK punctuation (minus ideographic space)
        | 0x3041..=0x3096 | 0x3099..=0x30ff // Hiragana, Katakana
        | 0x3131..=0x318e                // Hangul compatibility Jamo
        | 0x4e00..=0x9fff                // CJK unified ideographs
        | 0xac00..=0xd7a3                // Hangul syllables
        | 0xff01..=0xff9f                // fullwidth and halfwidth forms
    )
}

fn is_control(c: char) -> bool {
    matches!(c as u32, 0..=0x1f | 0x7f..=0x9f)
}

fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ');
    let b = stem.as_bytes();
    let eq = |s: &str| stem.eq_ignore_ascii_case(s);
    if eq("CON") || eq("PRN") || eq("AUX") || eq("NUL") || eq("CONIN$") || eq("CONOUT$") {
        return true;
    }
    if b.len() == 4 && (b[..3].eq_ignore_ascii_case(b"COM") || b[..3].eq_ignore_ascii_case(b"LPT"))
    {
        return b[3].is_ascii_digit();
    }
    // COM¹ COM² COM³ LPT¹ ... (superscript digits are device names too)
    if stem.len() == 5
        && stem.is_char_boundary(3)
        && (stem[..3].eq_ignore_ascii_case("COM") || stem[..3].eq_ignore_ascii_case("LPT"))
    {
        return matches!(&stem[3..], "¹" | "²" | "³");
    }
    false
}

/// Whether `f` can be used, unchanged, as one path component on Linux,
/// macOS and Windows. The first problem found is returned.
pub fn check(f: &str) -> Result<(), Unsafe> {
    if f.is_empty() {
        return Err(Unsafe::Empty);
    }
    if f.contains(['/', '\\']) {
        return Err(Unsafe::Separator);
    }
    if f == "." || f == ".." {
        return Err(Unsafe::DotName);
    }
    if f.chars().any(is_control) {
        return Err(Unsafe::Control);
    }
    if !f.chars().all(printable) {
        return Err(Unsafe::Unprintable);
    }
    if f.contains(':') {
        return Err(Unsafe::Colon);
    }
    if f.contains(['<', '>', '"', '|', '?', '*']) {
        return Err(Unsafe::WindowsInvalid);
    }
    if reserved(f) {
        return Err(Unsafe::Reserved);
    }
    if f.ends_with(['.', ' ']) {
        return Err(Unsafe::TrailingDotOrSpace);
    }
    if f.len() > 255 {
        return Err(Unsafe::TooLong);
    }
    Ok(())
}

/// The last path component, treating both `/` and `\` as separators (what
/// Django, busboy, Rack and PHP keep; Go on Linux only splits at `/`).
pub fn basename(f: &str) -> &str {
    match f.rfind(['/', '\\']) {
        Some(i) => &f[i + 1..],
        None => f,
    }
}

/// A name that passes [`check`], derived from `f`, or `None` when nothing
/// usable is left. Takes the [`basename`], deletes control and non-printable
/// characters, replaces `:` and Windows-invalid characters with `_`, trims
/// trailing dots and spaces, prefixes `_` to device names and cuts the result
/// to 255 bytes (keeping the extension when it is short).
pub fn sanitize(f: &str) -> Option<String> {
    let mut s = String::new();
    for c in basename(f).chars() {
        if is_control(c) || !printable(c) {
            continue;
        }
        s.push(if matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*') {
            '_'
        } else {
            c
        });
    }
    while s.ends_with(['.', ' ']) {
        s.pop();
    }
    if s.is_empty() || s == "." || s == ".." {
        return None;
    }
    if reserved(&s) {
        s.insert(0, '_');
    }
    if s.len() > 255 {
        let ext = match s.rfind('.') {
            Some(i) if s.len() - i <= 16 && i > 0 => String::from(&s[i..]),
            _ => String::new(),
        };
        let mut cut = 255 - ext.len();
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        while s.ends_with(['.', ' ']) {
            s.pop();
        }
        s.push_str(&ext);
    }
    debug_assert!(check(&s).is_ok(), "sanitize produced an unsafe name");
    Some(s)
}
