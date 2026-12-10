//! A small pull parser for the XML that spreadsheet packages hold.
//!
//! - Element and attribute names are reported by local name (`x:c` and `c` are the same
//!   element), so prefixed SpreadsheetML (`<x:worksheet xmlns:x="…">`) and Strict OOXML
//!   read like the usual files. Namespace declarations are not reported as attributes.
//! - Text and attribute values come back with the five predefined entities and character
//!   references decoded; other entity references stay as written. `<!DOCTYPE …>` is skipped
//!   and never expanded, so there is no entity blow-up. CDATA sections are text.
//! - Depth is limited ([`MAX_DEPTH`]); end tags must match start tags (by local name, so
//!   `<c>…</x:c>` passes). Every step moves
//!   forward through the input, so time is linear in its length; truncated or broken input
//!   is an error, never a panic.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

/// Deepest element nesting accepted.
pub const MAX_DEPTH: usize = 256;

/// What can go wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlError {
    /// Malformed XML; the text says what and the number is the byte offset.
    Syntax(&'static str, usize),
    /// Nested deeper than [`MAX_DEPTH`].
    TooDeep,
}

/// One step through the document.
#[derive(Debug, PartialEq)]
pub enum Ev<'a> {
    /// A start tag (`empty` for `<x/>`, which reports no `End`). Its attributes are in
    /// [`Parser::attr`] until the next call to [`Parser::next`].
    Start { name: &'a str, empty: bool },
    /// An end tag.
    End { name: &'a str },
    /// Character data (a text node may arrive in several pieces).
    Text(Cow<'a, str>),
}

/// The parser.
pub struct Parser<'a> {
    s: &'a str,
    pos: usize,
    stack: Vec<&'a str>,
    attrs: Vec<(&'a str, Cow<'a, str>)>,
    done_root: bool,
}

fn local(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

fn is_name_byte(b: u8) -> bool {
    !matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>' | b'=' | b'<' | b'"' | b'\'')
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from > hay.len() {
        return None;
    }
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        i += hay[i..].iter().position(|&b| b == first)?;
        if i + needle.len() <= hay.len() && &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Decodes the bytes of an XML part to text: UTF-8 (with or without BOM) or UTF-16 with a
/// BOM. Malformed sequences become U+FFFD.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    if let [0xEF, 0xBB, 0xBF, rest @ ..] = bytes {
        return String::from_utf8_lossy(rest);
    }
    let utf16 = |be: bool, rest: &[u8]| -> Cow<'_, str> {
        let units = rest.chunks(2).map(|c| {
            if c.len() < 2 {
                0xFFFD
            } else if be {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        });
        Cow::Owned(char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(false, rest),
        [0xFE, 0xFF, rest @ ..] => utf16(true, rest),
        _ => String::from_utf8_lossy(bytes),
    }
}

/// Decodes entity and character references in `raw`; with `attr`, also turns tab, CR and
/// LF into spaces as XML attribute-value normalization does.
pub fn unescape(raw: &str, attr: bool) -> Cow<'_, str> {
    let b = raw.as_bytes();
    let special = |c: u8| c == b'&' || c == b'\r' || (attr && (c == b'\t' || c == b'\n'));
    if !b.iter().any(|&c| special(c)) {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut start = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'&' {
            let semi = b[i + 1..].iter().take(12).position(|&x| x == b';').map(|p| i + 1 + p);
            if let Some(j) = semi {
                let ent = &raw[i + 1..j];
                let rep: Option<char> = match ent {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        Some(u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
                    }
                    _ if ent.starts_with('#') => {
                        Some(ent[1..].parse::<u32>().ok().and_then(char::from_u32).unwrap_or('\u{FFFD}'))
                    }
                    _ => None,
                };
                if let Some(ch) = rep {
                    out.push_str(&raw[start..i]);
                    out.push(if ch == '\0' { '\u{FFFD}' } else { ch });
                    i = j + 1;
                    start = i;
                    continue;
                }
            }
            i += 1;
        } else if c == b'\r' {
            // XML end-of-line handling: CR LF and lone CR become LF (a CR written as
            // `&#13;` is kept, because references are decoded after this step).
            out.push_str(&raw[start..i]);
            out.push(if attr { ' ' } else { '\n' });
            i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
            start = i;
        } else if attr && (c == b'\t' || c == b'\n') {
            out.push_str(&raw[start..i]);
            out.push(' ');
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&raw[start..]);
    Cow::Owned(out)
}

impl<'a> Parser<'a> {
    /// A parser over decoded text (see [`decode`]).
    pub fn new(s: &'a str) -> Parser<'a> {
        Parser { s, pos: 0, stack: Vec::new(), attrs: Vec::new(), done_root: false }
    }

    /// Current nesting depth (number of open elements).
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// The value of the current start tag's attribute with this local name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_ref())
    }

    fn err<T>(&self, what: &'static str) -> Result<T, XmlError> {
        Err(XmlError::Syntax(what, self.pos))
    }

    fn skip_ws(&mut self) {
        let b = self.s.as_bytes();
        while self.pos < b.len() && matches!(b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn name(&mut self) -> &'a str {
        let b = self.s.as_bytes();
        let start = self.pos;
        while self.pos < b.len() && is_name_byte(b[self.pos]) {
            self.pos += 1;
        }
        &self.s[start..self.pos]
    }

    /// The next event, or `None` at the end of the document.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Ev<'a>>, XmlError> {
        let s = self.s;
        let b = s.as_bytes();
        loop {
            if self.pos >= b.len() {
                if !self.stack.is_empty() {
                    return self.err("document ends inside an element");
                }
                return Ok(None);
            }
            if b[self.pos] != b'<' {
                let start = self.pos;
                let end = b[start..].iter().position(|&c| c == b'<').map_or(b.len(), |p| start + p);
                self.pos = end;
                if self.stack.is_empty() {
                    // whitespace (or junk) outside the root element
                    continue;
                }
                return Ok(Some(Ev::Text(unescape(&s[start..end], false))));
            }
            let rest = &b[self.pos..];
            if rest.starts_with(b"<?") {
                match find(b, self.pos + 2, b"?>") {
                    Some(e) => self.pos = e + 2,
                    None => return self.err("unterminated processing instruction"),
                }
                continue;
            }
            if rest.starts_with(b"<!--") {
                match find(b, self.pos + 4, b"-->") {
                    Some(e) => self.pos = e + 3,
                    None => return self.err("unterminated comment"),
                }
                continue;
            }
            if rest.starts_with(b"<![CDATA[") {
                let start = self.pos + 9;
                match find(b, start, b"]]>") {
                    Some(e) => {
                        self.pos = e + 3;
                        if self.stack.is_empty() {
                            continue;
                        }
                        return Ok(Some(Ev::Text(Cow::Borrowed(&s[start..e]))));
                    }
                    None => return self.err("unterminated CDATA section"),
                }
            }
            if rest.starts_with(b"<!") {
                // DOCTYPE (with an internal subset) or another declaration: skipped
                let mut i = self.pos + 2;
                let mut bracket = 0usize;
                let mut quote = 0u8;
                loop {
                    let Some(&c) = b.get(i) else { return self.err("unterminated declaration") };
                    i += 1;
                    if quote != 0 {
                        if c == quote {
                            quote = 0;
                        }
                    } else if c == b'"' || c == b'\'' {
                        quote = c;
                    } else if c == b'[' {
                        bracket += 1;
                    } else if c == b']' {
                        bracket = bracket.saturating_sub(1);
                    } else if c == b'>' && bracket == 0 {
                        break;
                    }
                }
                self.pos = i;
                continue;
            }
            if rest.starts_with(b"</") {
                self.pos += 2;
                let name = self.name();
                self.skip_ws();
                if b.get(self.pos) != Some(&b'>') {
                    return self.err("malformed end tag");
                }
                self.pos += 1;
                // matched by local name: `<c>…</x:c>` from a sloppy writer still reads
                match self.stack.pop() {
                    Some(open) if local(open) == local(name) => {}
                    _ => return self.err("end tag does not match start tag"),
                }
                if self.stack.is_empty() {
                    self.done_root = true;
                }
                return Ok(Some(Ev::End { name: local(name) }));
            }
            // start tag
            self.pos += 1;
            let name = self.name();
            if name.is_empty() {
                return self.err("malformed start tag");
            }
            if self.stack.is_empty() && self.done_root {
                return self.err("content after the root element");
            }
            self.attrs.clear();
            let empty;
            loop {
                let before = self.pos;
                self.skip_ws();
                match b.get(self.pos) {
                    None => return self.err("document ends inside a tag"),
                    Some(b'>') => {
                        self.pos += 1;
                        empty = false;
                        break;
                    }
                    Some(b'/') => {
                        if b.get(self.pos + 1) != Some(&b'>') {
                            return self.err("malformed empty-element tag");
                        }
                        self.pos += 2;
                        empty = true;
                        break;
                    }
                    Some(_) => {
                        if before == self.pos {
                            return self.err("attributes must be separated by white space");
                        }
                        let an = self.name();
                        if an.is_empty() {
                            return self.err("malformed attribute");
                        }
                        self.skip_ws();
                        if b.get(self.pos) != Some(&b'=') {
                            return self.err("attribute without a value");
                        }
                        self.pos += 1;
                        self.skip_ws();
                        let q = match b.get(self.pos) {
                            Some(&q @ (b'"' | b'\'')) => q,
                            _ => return self.err("attribute value is not quoted"),
                        };
                        let vstart = self.pos + 1;
                        let Some(vend) = b[vstart..].iter().position(|&c| c == q).map(|p| vstart + p) else {
                            return self.err("unterminated attribute value");
                        };
                        self.pos = vend + 1;
                        if an == "xmlns" || an.starts_with("xmlns:") {
                            continue;
                        }
                        self.attrs.push((local(an), unescape(&s[vstart..vend], true)));
                    }
                }
            }
            if empty {
                if self.stack.is_empty() {
                    self.done_root = true;
                }
            } else {
                if self.stack.len() >= MAX_DEPTH {
                    return Err(XmlError::TooDeep);
                }
                self.stack.push(name);
            }
            return Ok(Some(Ev::Start { name: local(name), empty }));
        }
    }

    /// Skips the rest of the element whose start tag was just returned (not for empty
    /// elements).
    pub fn skip_element(&mut self) -> Result<(), XmlError> {
        let depth = self.stack.len();
        while self.stack.len() >= depth {
            if self.next()?.is_none() {
                return self.err("document ends inside an element");
            }
        }
        Ok(())
    }
}

/// Decodes SpreadsheetML `_xHHHH_` escapes (ECMA-376 Part 1, 22.9.2.19 `ST_Xstring`):
/// `_x000D_` is a carriage return, `_x005F_` an underscore (so `_x005F_x0041_` stays
/// `_x0041_`). UTF-16 surrogate pairs written as two escapes join; a lone surrogate becomes
/// U+FFFD.
pub fn unescape_x(s: &str) -> Cow<'_, str> {
    let b = s.as_bytes();
    let at = |i: usize| -> Option<u16> {
        if i + 7 <= b.len() && b[i] == b'_' && (b[i + 1] == b'x' || b[i + 1] == b'X') && b[i + 6] == b'_' {
            let h = &s[i + 2..i + 6];
            if h.bytes().all(|c| c.is_ascii_hexdigit()) {
                return u16::from_str_radix(h, 16).ok();
            }
        }
        None
    };
    if !s.contains("_x") && !s.contains("_X") {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut start = 0;
    while i < b.len() {
        if b[i] == b'_' {
            if let Some(u) = at(i) {
                out.push_str(&s[start..i]);
                i += 7;
                if (0xD800..0xDC00).contains(&u) {
                    if let Some(lo @ 0xDC00..=0xDFFF) = at(i) {
                        let c = 0x10000 + (((u as u32) - 0xD800) << 10) + ((lo as u32) - 0xDC00);
                        out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                        i += 7;
                    } else {
                        out.push('\u{FFFD}');
                    }
                } else {
                    out.push(char::from_u32(u as u32).unwrap_or('\u{FFFD}'));
                }
                start = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[start..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn events(x: &str) -> Result<Vec<String>, XmlError> {
        let mut p = Parser::new(x);
        let mut out = vec![];
        while let Some(e) = p.next()? {
            out.push(match e {
                Ev::Start { name, empty } => {
                    let mut s = alloc::format!("<{name}");
                    for (k, v) in &p.attrs {
                        s.push_str(&alloc::format!(" {k}={v}"));
                    }
                    if empty {
                        s.push('/');
                    }
                    s
                }
                Ev::End { name } => alloc::format!("</{name}"),
                Ev::Text(t) => alloc::format!("'{t}'"),
            });
        }
        Ok(out)
    }

    #[test]
    fn basics() {
        let e = events("<?xml version='1.0'?><!DOCTYPE x [<!ENTITY a 'b>'>]><x:a xmlns:x='u' r:id=\"1\" b='&lt;&#65;&#x42;&bogus;'>t<![CDATA[<c>]]><!-- c --><b/></x:a>").unwrap();
        assert_eq!(e, ["<a id=1 b=<AB&bogus;", "'t'", "'<c>'", "<b/", "</a"]);
        assert!(events("<a><b></a>").is_err());
        assert_eq!(events("<x:a><c></x:c></a>").unwrap(), ["<a", "<c", "</c", "</a"]);
        assert!(events("<a>").is_err());
        assert!(events("<a b='1>").is_err());
        assert!(events("<a/><b/>").is_err());
        assert_eq!(events("<a>x\r\ny\rz&#13;</a>").unwrap(), ["<a", "'x\ny\nz\r'", "</a"]);
        assert_eq!(events("<a b='x\ty&#9;'/>").unwrap(), ["<a b=x y\t/"]);
        let deep: String = "<a>".repeat(MAX_DEPTH + 1);
        assert_eq!(events(&deep), Err(XmlError::TooDeep));
    }

    #[test]
    fn xstring() {
        assert_eq!(unescape_x("a_x000D_b"), "a\rb");
        assert_eq!(unescape_x("_x005F_x0041_"), "_x0041_");
        assert_eq!(unescape_x("_xD83D__xDE00_"), "😀");
        assert_eq!(unescape_x("_xD83D_x"), "\u{FFFD}x");
        assert_eq!(unescape_x("_x12_ _xZZZZ_"), "_x12_ _xZZZZ_");
    }

    #[test]
    fn decoding() {
        assert_eq!(decode(b"\xEF\xBB\xBF<a/>"), "<a/>");
        assert_eq!(decode(b"\xFF\xFE<\0a\0/\0>\0"), "<a/>");
        assert_eq!(decode(b"\xFE\xFF\0<\0a\0/\0>"), "<a/>");
    }
}
