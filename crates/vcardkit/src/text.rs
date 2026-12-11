//! TEXT values: backslash escapes and the `;` and `,` separators of
//! structured (N, ADR, ORG) and list (CATEGORIES) values.
use alloc::string::String;
use alloc::vec::Vec;

/// `s` escaped as a TEXT value. vCard 3.0 and 4.0 (RFC 6350 §3.4): `\` `,`
/// `;` and line breaks become `\\` `\,` `\;` `\n`. vCard 2.1 (`v21`) escapes
/// only `\` and `;` and keeps line breaks, which QUOTED-PRINTABLE encodes.
///
/// ```
/// assert_eq!(vcardkit::escape_text("교사, 담임; 1반\n", false), "교사\\, 담임\\; 1반\\n");
/// assert_eq!(vcardkit::escape_text("교사, 담임; 1반", true), "교사, 담임\\; 1반");
/// ```
pub fn escape_text(s: &str, v21: bool) -> String {
    escape(s, v21, false)
}

/// Like [`escape_text`] for one item of a list value (CATEGORIES): a comma
/// is escaped in every version, because it separates the items.
pub fn escape_list_item(s: &str, v21: bool) -> String {
    escape(s, v21, true)
}

fn escape(s: &str, v21: bool, list: bool) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' if list || !v21 => o.push_str("\\,"),
            '\r' | '\n' if !v21 => {
                if c == '\r' && it.peek() == Some(&'\n') {
                    it.next();
                }
                o.push_str("\\n");
            }
            c => o.push(c),
        }
    }
    o
}

/// Removes TEXT escapes: `\\` `\;` `\,` `\"` and `\n` or `\N` (a line
/// break). Any other backslash stays as it is, and is counted: the count
/// is the second value.
///
/// ```
/// assert_eq!(vcardkit::unescape_text("첫째\\n둘째\\, 셋째\\; 넷째\\\\"), (String::from("첫째\n둘째, 셋째; 넷째\\"), 0));
/// assert_eq!(vcardkit::unescape_text("http\\://x"), (String::from("http\\://x"), 1));
/// ```
pub fn unescape_text(s: &str) -> (String, u32) {
    if !s.contains('\\') {
        return (String::from(s), 0);
    }
    let mut o = String::with_capacity(s.len());
    let mut bad = 0;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => o.push('\n'),
            Some(e @ ('\\' | ';' | ',' | '"')) => o.push(e),
            Some(e) => {
                bad += 1;
                o.push('\\');
                o.push(e);
            }
            None => {
                bad += 1;
                o.push('\\');
            }
        }
    }
    (o, bad)
}

/// `s` split at each `sep` that no backslash escapes (`\;` and `\\;` are
/// told apart). The pieces keep their escapes.
///
/// ```
/// assert_eq!(vcardkit::split_escaped("홍;길동\\;x;;", ';'), vec!["홍", "길동\\;x", "", ""]);
/// assert_eq!(vcardkit::split_escaped("a\\\\;b", ';'), vec!["a\\\\", "b"]);
/// ```
pub fn split_escaped(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        if c == '\\' {
            it.next();
        } else if c == sep {
            out.push(&s[from..i]);
            from = i + c.len_utf8();
        }
    }
    out.push(&s[from..]);
    out
}

/// Whether `s` has a `,` or `;` without a backslash before it: TEXT that a
/// careful reader cuts at that point.
pub fn has_unescaped_separator(s: &str) -> bool {
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                it.next();
            }
            ',' | ';' => return true,
            _ => {}
        }
    }
    false
}
