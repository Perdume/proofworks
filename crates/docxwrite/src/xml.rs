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

/// `<tag w:val="n"/>`.
pub fn val_num<T: core::fmt::Display>(out: &mut String, tag: &str, value: T) {
    let _ = write!(out, "<{tag} w:val=\"{value}\"/>");
}

/// `<tag w:val="text"/>`, value escaped.
pub fn val_str(out: &mut String, tag: &str, value: &str) {
    out.push('<');
    out.push_str(tag);
    attr(out, "w:val", value);
    out.push_str("/>");
}

// ---------------------------------------------------------------------------
// Reader

/// A parsed element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Qualified name as written (`w:p`).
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

impl Element {
    /// Attribute value by qualified name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    /// Child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }
    /// First child element with `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }
    /// `w:val` of the first child element with `name`.
    pub fn child_val(&self, name: &str) -> Option<&str> {
        self.child(name).and_then(|e| e.attr("w:val"))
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

/// Nesting cap for the reader.
pub const MAX_DEPTH: usize = 256;

struct R<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

fn name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b':' || c >= 0x80
}

fn name_char(c: u8) -> bool {
    name_start(c) || c.is_ascii_digit() || c == b'-' || c == b'.'
}

impl R<'_> {
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(alloc::format!("XML: {what} at byte {}", self.i))
    }
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn starts(&self, p: &str) -> bool {
        self.b[self.i..].starts_with(p.as_bytes())
    }
    fn skip_past(&mut self, end: &str) -> Result<(), String> {
        match self.s[self.i..].find(end) {
            Some(k) => {
                self.i += k + end.len();
                Ok(())
            }
            None => self.err("unterminated construct"),
        }
    }
    fn name(&mut self) -> Result<String, String> {
        let st = self.i;
        if self.i >= self.b.len() || !name_start(self.b[self.i]) {
            return self.err("expected a name");
        }
        while self.i < self.b.len() && name_char(self.b[self.i]) {
            self.i += 1;
        }
        Ok(self.s[st..self.i].to_string())
    }
    /// Resolve references in `raw` and check characters.
    fn unescape(&self, raw: &str, out: &mut String) -> Result<(), String> {
        let mut rest = raw;
        while let Some(k) = rest.find(['&', '<']) {
            if rest.as_bytes()[k] == b'<' {
                return self.err("'<' in text or attribute");
            }
            push_checked(out, &rest[..k]).map_err(|e| alloc::format!("XML: {e}"))?;
            let tail = &rest[k + 1..];
            let semi = tail.find(';').ok_or_else(|| "XML: unterminated reference".to_string())?;
            let ent = &tail[..semi];
            let c = match ent {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| "XML: bad character reference".to_string())?,
                _ if ent.starts_with('#') => ent[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| "XML: bad character reference".to_string())?,
                _ => return Err(alloc::format!("XML: unknown entity &{ent};")),
            };
            if !(keep_char(c) || c == '\r') {
                return Err(alloc::format!("XML: reference to a character XML cannot carry (U+{:04X})", c as u32));
            }
            out.push(c);
            rest = &tail[semi + 1..];
        }
        push_checked(out, rest).map_err(|e| alloc::format!("XML: {e}"))
    }
    fn element(&mut self, depth: usize) -> Result<Element, String> {
        if depth > MAX_DEPTH {
            return self.err("nested too deep");
        }
        // at '<'
        self.i += 1;
        let name = self.name()?;
        let mut el = Element { name, ..Element::default() };
        loop {
            self.ws();
            match self.b.get(self.i) {
                Some(b'/') => {
                    if self.b.get(self.i + 1) != Some(&b'>') {
                        return self.err("expected />");
                    }
                    self.i += 2;
                    return Ok(el);
                }
                Some(b'>') => {
                    self.i += 1;
                    break;
                }
                Some(_) => {
                    let k = self.name()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b'=') {
                        return self.err("expected =");
                    }
                    self.i += 1;
                    self.ws();
                    let q = match self.b.get(self.i) {
                        Some(&q @ (b'"' | b'\'')) => q,
                        _ => return self.err("expected a quoted value"),
                    };
                    self.i += 1;
                    let st = self.i;
                    while self.i < self.b.len() && self.b[self.i] != q {
                        self.i += 1;
                    }
                    if self.i >= self.b.len() {
                        return self.err("unterminated attribute");
                    }
                    let raw = &self.s[st..self.i];
                    self.i += 1;
                    let mut v = String::new();
                    // attribute value normalization: literal whitespace becomes a space
                    let norm: String =
                        raw.chars().map(|c| if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c }).collect();
                    self.unescape(&norm, &mut v)?;
                    if el.attrs.iter().any(|(a, _)| *a == k) {
                        return self.err("duplicate attribute");
                    }
                    el.attrs.push((k, v));
                }
                None => return self.err("unterminated tag"),
            }
        }
        // content
        loop {
            let st = self.i;
            while self.i < self.b.len() && self.b[self.i] != b'<' {
                self.i += 1;
            }
            if self.i > st {
                let mut t = String::new();
                let raw = &self.s[st..self.i];
                if raw.contains("]]>") {
                    return self.err("]]> in text");
                }
                self.unescape(raw, &mut t)?;
                // line-end normalization
                let t = t.replace("\r\n", "\n").replace('\r', "\n");
                match el.children.last_mut() {
                    Some(Node::Text(prev)) => prev.push_str(&t),
                    _ => el.children.push(Node::Text(t)),
                }
            }
            if self.i >= self.b.len() {
                return self.err("unterminated element");
            }
            if self.starts("</") {
                self.i += 2;
                let n = self.name()?;
                if n != el.name {
                    return self.err("mismatched end tag");
                }
                self.ws();
                if self.b.get(self.i) != Some(&b'>') {
                    return self.err("expected >");
                }
                self.i += 1;
                return Ok(el);
            } else if self.starts("<!--") {
                self.skip_past("-->")?;
            } else if self.starts("<![CDATA[") {
                let st = self.i + 9;
                self.skip_past("]]>")?;
                let mut t = String::new();
                push_checked(&mut t, &self.s[st..self.i - 3]).map_err(|e| alloc::format!("XML: {e}"))?;
                el.children.push(Node::Text(t));
            } else if self.starts("<?") {
                self.skip_past("?>")?;
            } else {
                let child = self.element(depth + 1)?;
                el.children.push(Node::Element(child));
            }
        }
    }
}

fn push_checked(out: &mut String, s: &str) -> Result<(), String> {
    for c in s.chars() {
        if !(keep_char(c) || c == '\r') {
            return Err(alloc::format!("character XML cannot carry (U+{:04X})", c as u32));
        }
        out.push(c);
    }
    Ok(())
}

/// Parse a whole document: optional declaration, comments, one root element.
/// No DTDs; namespaces are left as prefixes.
pub fn parse(bytes: &[u8]) -> Result<Element, String> {
    let s = core::str::from_utf8(bytes).map_err(|_| "XML: not UTF-8".to_string())?;
    let mut r = R { s, b: s.as_bytes(), i: 0 };
    if r.starts("\u{FEFF}") {
        r.i = 3;
    }
    let mut root = None;
    loop {
        r.ws();
        if r.i >= r.b.len() {
            break;
        }
        if r.starts("<?") {
            r.skip_past("?>")?;
        } else if r.starts("<!--") {
            r.skip_past("-->")?;
        } else if r.starts("<!") {
            return r.err("DTD not allowed");
        } else if r.b[r.i] == b'<' {
            if root.is_some() {
                return r.err("second root element");
            }
            root = Some(r.element(0)?);
        } else {
            return r.err("text outside the root element");
        }
    }
    root.ok_or_else(|| "XML: no root element".to_string())
}
