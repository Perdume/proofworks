//! TEXT values (RFC 5545 §3.3.11): `\\`, `\;`, `\,` and `\n` escapes.
use alloc::string::String;
use alloc::vec::Vec;

/// `s` as a TEXT value: backslash, semicolon and comma escaped, each line
/// break (CRLF, LF or CR) written as `\n`.
///
/// ```
/// assert_eq!(icskit::escape_text("회의, 2층; A\\B\n끝"), "회의\\, 2층\\; A\\\\B\\n끝");
/// ```
pub fn escape_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                o.push_str("\\n");
            }
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o
}

/// What reading a TEXT value found besides its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextNotes {
    /// A `,` or `;` without a backslash (RFC 5545 requires the escape; most
    /// readers keep the character, a strict one may cut the value there).
    pub unescaped: bool,
    /// A backslash before a character other than `\ ; , n N`. `\:` is read
    /// as `:` (writers that escape colons mean one, and Python's icalendar
    /// reads it so); any other is kept with its backslash.
    pub bad_escape: bool,
}

/// Decodes a TEXT value. `\:` is a colon; another unknown escape keeps its
/// backslash.
///
/// ```
/// let (t, notes) = icskit::unescape_text("회의\\, 2층\\n3시, 끝");
/// assert_eq!(t, "회의, 2층\n3시, 끝");
/// assert!(notes.unescaped && !notes.bad_escape);
/// ```
pub fn unescape_text(s: &str) -> (String, TextNotes) {
    let mut notes = TextNotes::default();
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => o.push('\n'),
                Some(c @ ('\\' | ';' | ',')) => o.push(c),
                Some(':') => {
                    notes.bad_escape = true;
                    o.push(':');
                }
                Some(c) => {
                    notes.bad_escape = true;
                    o.push('\\');
                    o.push(c);
                }
                None => {
                    notes.bad_escape = true;
                    o.push('\\');
                }
            },
            ',' | ';' => {
                notes.unescaped = true;
                o.push(c);
            }
            c => o.push(c),
        }
    }
    (o, notes)
}

/// Splits a list-valued TEXT property (CATEGORIES, RESOURCES) at commas that
/// are not escaped, and decodes each item.
pub fn split_text_list(s: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n' | 'N') => cur.push('\n'),
                Some(c @ ('\\' | ';' | ',' | ':')) => cur.push(c),
                Some(c) => {
                    cur.push('\\');
                    cur.push(c);
                }
                None => cur.push('\\'),
            },
            ',' => items.push(core::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    items.push(cur);
    items
}
