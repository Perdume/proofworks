//! XML output helpers and a small, strict XML reader (used by [`crate::check`]
//! and [`crate::readback`] to read written parts back).

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

/// Whether XML 1.0 can carry `c` at all (`Char` production), and we keep it.
/// Carriage return is legal XML but is dropped: a line break is `\n`.
pub fn keep_char(c: char) -> bool {
    matches!(c, '\t' | '\n') || (c >= ' ' && c != '\u{FFFE}' && c != '\u{FFFF}')
}

/// Append `s` as element text: `&`, `<`, `>` escaped, unusable characters dropped.
pub fn push_text(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if keep_char(c) => out.push(c),
            _ => {}
        }
    }
}

/// Append `s` as an attribute value (inside double quotes): `& < > "` and
/// tab / line feed escaped as references so they survive attribute normalization.
pub fn push_attr(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            c if keep_char(c) => out.push(c),
            _ => {}
        }
    }
}

/// `name="value"` with a leading space; value escaped.
pub fn attr(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    push_attr(out, value);
    out.push('"');
}

/// `name="n"` with a leading space.
pub fn attr_num<T: core::fmt::Display>(out: &mut String, name: &str, value: T) {
    let _ = write!(out, " {name}=\"{value}\"");
}

// ---------------------------------------------------------------------------
// Reader

/// A parsed element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Qualified name as written (`hp:p`).
    pub name: String,
    /// Attributes in document order, values with references resolved.
    pub attrs: Vec<(String, String)>,
    /// Child nodes.
    pub children: Vec<Node>,
}

/// A child node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

/// Why a part is not well-formed XML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset.
    pub at: usize,
    pub what: &'static str,
}

impl Element {
    /// Attribute value.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    /// Child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }
    /// First child element with this name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }
    /// Local part of the name (after the prefix).
    pub fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or("")
    }
    /// Every descendant element (depth first, document order), self included.
    pub fn descendants(&self) -> Vec<&Element> {
        let mut out = Vec::new();
        let mut stack = alloc::vec![self];
        while let Some(e) = stack.pop() {
            out.push(e);
            let kids: Vec<&Element> = e.elements().collect();
            for k in kids.into_iter().rev() {
                stack.push(k);
            }
        }
        out
    }
    /// Concatenated text of direct text children.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            if let Node::Text(t) = n {
                s.push_str(t);
            }
        }
        s
    }
}

/// Nesting depth cap for the reader.
pub const MAX_DEPTH: usize = 256;

struct Reader<'a> {
    s: &'a [u8],
    i: usize,
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.') || b >= 0x80
}

impl<'a> Reader<'a> {
    fn err<T>(&self, what: &'static str) -> Result<T, XmlError> {
        Err(XmlError { at: self.i, what })
    }
    fn starts(&self, p: &[u8]) -> bool {
        self.s[self.i..].starts_with(p)
    }
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn name(&mut self) -> Result<String, XmlError> {
        let st = self.i;
        while self.i < self.s.len() && is_name_char(self.s[self.i]) {
            self.i += 1;
        }
        if st == self.i || self.s[st].is_ascii_digit() || matches!(self.s[st], b'-' | b'.') {
            return self.err("bad name");
        }
        match core::str::from_utf8(&self.s[st..self.i]) {
            Ok(n) => Ok(n.to_string()),
            Err(_) => self.err("name not UTF-8"),
        }
    }
    fn skip_until(&mut self, end: &[u8], what: &'static str) -> Result<(), XmlError> {
        while self.i < self.s.len() {
            if self.starts(end) {
                self.i += end.len();
                return Ok(());
            }
            self.i += 1;
        }
        self.err(what)
    }
    /// Decode text with references until `stop` (exclusive).
    fn decode(&self, raw: &[u8], base: usize, attr: bool) -> Result<String, XmlError> {
        let text = core::str::from_utf8(raw).map_err(|_| XmlError { at: base, what: "text not UTF-8" })?;
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(p) = rest.find(|c| c == '&' || c == '<' || (attr && matches!(c, '\t' | '\n' | '\r'))) {
            let (head, tail) = rest.split_at(p);
            push_checked(&mut out, head, base)?;
            let c = tail.as_bytes()[0];
            if c == b'<' {
                return Err(XmlError { at: base, what: "< in attribute" });
            }
            if c != b'&' {
                out.push(' '); // attribute value normalization
                rest = &tail[1..];
                continue;
            }
            let semi = tail.find(';').ok_or(XmlError { at: base, what: "unterminated reference" })?;
            let r = &tail[1..semi];
            let ch = match r {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ if r.starts_with("#x") => char_ref(&r[2..], 16, base)?,
                _ if r.starts_with('#') => char_ref(&r[1..], 10, base)?,
                _ => return Err(XmlError { at: base, what: "unknown entity" }),
            };
            out.push(ch);
            rest = &tail[semi + 1..];
        }
        push_checked(&mut out, rest, base)?;
        Ok(out)
    }
}

fn push_checked(out: &mut String, s: &str, base: usize) -> Result<(), XmlError> {
    for c in s.chars() {
        if !(keep_char(c) || c == '\r') {
            return Err(XmlError { at: base, what: "character not allowed in XML" });
        }
    }
    out.push_str(s);
    Ok(())
}

fn char_ref(digits: &str, radix: u32, base: usize) -> Result<char, XmlError> {
    let bad = XmlError { at: base, what: "bad character reference" };
    if digits.is_empty() || digits.len() > 8 {
        return Err(bad);
    }
    let v = u32::from_str_radix(digits, radix).map_err(|_| bad.clone())?;
    let c = char::from_u32(v).ok_or(bad.clone())?;
    if keep_char(c) || c == '\r' { Ok(c) } else { Err(bad) }
}

/// Parse one XML document (declaration, comments and processing instructions
/// skipped; DOCTYPE refused) into its root element.
pub fn parse(bytes: &[u8]) -> Result<Element, XmlError> {
    let mut r = Reader { s: bytes, i: 0 };
    if r.starts(b"\xEF\xBB\xBF") {
        r.i = 3;
    }
    // prolog
    loop {
        r.skip_ws();
        if r.starts(b"<?") {
            r.skip_until(b"?>", "unterminated processing instruction")?;
        } else if r.starts(b"<!--") {
            r.skip_until(b"-->", "unterminated comment")?;
        } else if r.starts(b"<!") {
            return r.err("DOCTYPE not accepted");
        } else {
            break;
        }
    }
    if !r.starts(b"<") {
        return r.err("no root element");
    }
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    while r.i < r.s.len() {
        if root.is_some() {
            r.skip_ws();
            if r.i >= r.s.len() {
                break;
            }
            if r.starts(b"<!--") {
                r.skip_until(b"-->", "unterminated comment")?;
                continue;
            }
            if r.starts(b"<?") {
                r.skip_until(b"?>", "unterminated processing instruction")?;
                continue;
            }
            return r.err("content after the root element");
        }
        if r.starts(b"<!--") {
            r.skip_until(b"-->", "unterminated comment")?;
        } else if r.starts(b"<![CDATA[") {
            let st = r.i + 9;
            r.skip_until(b"]]>", "unterminated CDATA")?;
            let raw = &r.s[st..r.i - 3];
            let t = core::str::from_utf8(raw).map_err(|_| XmlError { at: st, what: "text not UTF-8" })?;
            let mut s = String::new();
            push_checked(&mut s, t, st)?;
            match stack.last_mut() {
                Some(top) => top.children.push(Node::Text(s)),
                None => return r.err("text outside the root"),
            }
        } else if r.starts(b"<?") {
            r.skip_until(b"?>", "unterminated processing instruction")?;
        } else if r.starts(b"</") {
            r.i += 2;
            let n = r.name()?;
            r.skip_ws();
            if !r.starts(b">") {
                return r.err("bad end tag");
            }
            r.i += 1;
            let e = match stack.pop() {
                Some(e) => e,
                None => return r.err("end tag without start"),
            };
            if e.name != n {
                return r.err("mismatched end tag");
            }
            match stack.last_mut() {
                Some(top) => top.children.push(Node::Element(e)),
                None => root = Some(e),
            }
        } else if r.starts(b"<") {
            r.i += 1;
            let mut e = Element { name: r.name()?, ..Element::default() };
            loop {
                let had_ws = r.i < r.s.len() && matches!(r.s[r.i], b' ' | b'\t' | b'\n' | b'\r');
                r.skip_ws();
                if r.starts(b"/>") || r.starts(b">") {
                    break;
                }
                if !had_ws {
                    return r.err("attributes need white space between them");
                }
                let k = r.name()?;
                r.skip_ws();
                if !r.starts(b"=") {
                    return r.err("attribute without =");
                }
                r.i += 1;
                r.skip_ws();
                let q = match r.s.get(r.i) {
                    Some(&q) if q == b'"' || q == b'\'' => q,
                    _ => return r.err("unquoted attribute"),
                };
                r.i += 1;
                let st = r.i;
                while r.i < r.s.len() && r.s[r.i] != q {
                    r.i += 1;
                }
                if r.i >= r.s.len() {
                    return r.err("unterminated attribute");
                }
                let v = r.decode(&r.s[st..r.i], st, true)?;
                r.i += 1;
                if e.attrs.iter().any(|(a, _)| *a == k) {
                    return r.err("duplicate attribute");
                }
                e.attrs.push((k, v));
            }
            if r.starts(b"/>") {
                r.i += 2;
                match stack.last_mut() {
                    Some(top) => top.children.push(Node::Element(e)),
                    None => root = Some(e),
                }
            } else {
                r.i += 1;
                if stack.len() >= MAX_DEPTH {
                    return r.err("nested too deep");
                }
                stack.push(e);
            }
        } else {
            let st = r.i;
            while r.i < r.s.len() && r.s[r.i] != b'<' {
                r.i += 1;
            }
            let raw = &r.s[st..r.i];
            if raw.windows(3).any(|w| w == b"]]>") {
                return Err(XmlError { at: st, what: "]]> in text" });
            }
            let t = r.decode(raw, st, false)?;
            match stack.last_mut() {
                Some(top) => top.children.push(Node::Text(t)),
                None => return Err(XmlError { at: st, what: "text outside the root" }),
            }
        }
    }
    if !stack.is_empty() {
        return r.err("unclosed element");
    }
    root.ok_or(XmlError { at: r.i, what: "no root element" })
}
