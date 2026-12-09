//! A small XML reader: a pull parser ([`Reader`]) and a tree built from it ([`Dom`]).
//!
//! Handles what office documents use: the XML declaration, comments, processing
//! instructions, CDATA sections, the five predefined entities and numeric
//! character references, namespace prefixes with scoping (`xmlns`, `xmlns:p`,
//! the bound `xml` prefix), end-of-line normalization, and a skipped DOCTYPE.
//! Entities declared in a DOCTYPE are never expanded (a reference to one is an
//! error), so entity expansion attacks have nothing to grow. Element depth,
//! attributes per element and input size have hard limits.
//!
//! Names are matched by namespace and local name: [`Ns`] folds the namespace
//! URIs this crate reads into a small enum (for example the transitional and
//! the strict WordprocessingML URIs are both [`Ns::W`]).

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

/// Deepest element nesting accepted.
pub const MAX_DEPTH: usize = 512;
/// Most attributes (namespace declarations included) on one element.
pub const MAX_ATTRS: usize = 1024;
/// Largest XML part accepted, in bytes.
pub const MAX_BYTES: usize = 256 << 20;

/// A namespace this crate tells apart. Every other URI is [`Ns::Other`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ns {
    /// No namespace (an unprefixed attribute, or an element outside any default namespace).
    None,
    /// `http://www.w3.org/XML/1998/namespace` (the `xml:` prefix).
    Xml,
    /// WordprocessingML main (transitional or strict).
    W,
    /// Office document relationships (`r:id`), transitional or strict.
    R,
    /// OPC package relationships (`.rels` parts).
    Rel,
    /// Markup compatibility (`mc:AlternateContent`).
    Mc,
    /// Office Math (`m:t`).
    M,
    /// Word 2010 shapes (`wps:txbx`).
    Wps,
    /// VML (`v:textbox`).
    V,
    /// HWPX paragraph (`hp:`), any year.
    Hp,
    /// HWPX section (`hs:`).
    Hs,
    /// HWPX head (`hh:`).
    Hh,
    /// HWPX core (`hc:`).
    Hc,
    /// OPF package (`opf:`) of `Contents/content.hpf`.
    Opf,
    /// ODF office.
    Office,
    /// ODF text.
    Text,
    /// ODF table.
    Table,
    /// ODF style.
    Style,
    /// ODF XSL-FO compatible attributes.
    Fo,
    /// ODF drawing.
    Draw,
    /// LibreOffice extensions (`loext:`).
    Loext,
    /// A prefix with no binding in scope.
    Unbound,
    /// Any other namespace.
    Other,
}

impl Ns {
    /// The namespace a URI names.
    pub fn of(uri: &str) -> Ns {
        match uri {
            "http://www.w3.org/XML/1998/namespace" => Ns::Xml,
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            | "http://purl.oclc.org/ooxml/wordprocessingml/main" => Ns::W,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            | "http://purl.oclc.org/ooxml/officeDocument/relationships" => Ns::R,
            "http://schemas.openxmlformats.org/package/2006/relationships" => Ns::Rel,
            "http://schemas.openxmlformats.org/markup-compatibility/2006" => Ns::Mc,
            "http://schemas.openxmlformats.org/officeDocument/2006/math"
            | "http://purl.oclc.org/ooxml/officeDocument/math" => Ns::M,
            "http://schemas.microsoft.com/office/word/2010/wordprocessingShape" => Ns::Wps,
            "urn:schemas-microsoft-com:vml" => Ns::V,
            "http://www.idpf.org/2007/opf/" | "http://www.idpf.org/2007/opf" => Ns::Opf,
            "urn:oasis:names:tc:opendocument:xmlns:office:1.0" => Ns::Office,
            "urn:oasis:names:tc:opendocument:xmlns:text:1.0" => Ns::Text,
            "urn:oasis:names:tc:opendocument:xmlns:table:1.0" => Ns::Table,
            "urn:oasis:names:tc:opendocument:xmlns:style:1.0" => Ns::Style,
            "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" => Ns::Fo,
            "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" => Ns::Draw,
            "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" => Ns::Loext,
            _ => {
                if let Some(rest) = uri.strip_prefix("http://www.hancom.co.kr/hwpml/") {
                    // e.g. 2011/paragraph, 2016/paragraph
                    let kind = rest.rsplit('/').next().unwrap_or("");
                    return match kind {
                        "paragraph" => Ns::Hp,
                        "section" => Ns::Hs,
                        "head" => Ns::Hh,
                        "core" => Ns::Hc,
                        _ => Ns::Other,
                    };
                }
                Ns::Other
            }
        }
    }
}

/// Why a part could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset in the part where reading stopped.
    pub offset: usize,
    /// What was wrong.
    pub msg: &'static str,
}

/// An attribute, namespace-resolved. Namespace declarations are not reported.
#[derive(Clone, Debug)]
pub struct Attr<'a> {
    /// Namespace of the attribute (unprefixed attributes have [`Ns::None`]).
    pub ns: Ns,
    /// Local name.
    pub local: &'a str,
    /// Value with entities and character references replaced.
    pub value: Cow<'a, str>,
}

/// One step of the pull parser.
#[derive(Clone, Debug)]
pub enum Event<'a> {
    /// A start tag (also reported for an empty element, followed by [`Event::End`]).
    /// Its attributes are in [`Reader::attrs`] until the next call to [`Reader::next`].
    Start {
        /// The element's namespace.
        ns: Ns,
        /// The element's local name.
        local: &'a str,
    },
    /// An end tag (or the end of an empty element).
    End,
    /// Character data or a CDATA section.
    Text(Cow<'a, str>),
}

#[derive(Clone, Copy)]
struct Binding<'a> {
    prefix: &'a str,
    ns: Ns,
    depth: usize,
}

/// The pull parser. Call [`Reader::next`] until it returns `Ok(None)`.
pub struct Reader<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    /// Open elements: their qualified names, to match end tags.
    open: Vec<&'a str>,
    bindings: Vec<Binding<'a>>,
    attrs: Vec<Attr<'a>>,
    pending_end: bool,
    seen_root: bool,
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_name_end(c: u8) -> bool {
    is_ws(c) || matches!(c, b'/' | b'>' | b'=' | b'<' | b'"' | b'\'')
}

impl<'a> Reader<'a> {
    /// A reader over a whole XML part. A leading byte order mark is skipped.
    pub fn new(s: &'a str) -> Result<Self, XmlError> {
        if s.len() > MAX_BYTES {
            return Err(XmlError { offset: MAX_BYTES, msg: "part is larger than the limit" });
        }
        let pos = if s.starts_with('\u{feff}') { 3 } else { 0 };
        Ok(Reader {
            s,
            b: s.as_bytes(),
            pos,
            open: Vec::new(),
            bindings: Vec::new(),
            attrs: Vec::new(),
            pending_end: false,
            seen_root: false,
        })
    }

    /// Attributes of the last [`Event::Start`].
    pub fn attrs(&self) -> &[Attr<'a>] {
        &self.attrs
    }

    /// Current element depth (1 inside the root element).
    pub fn depth(&self) -> usize {
        self.open.len()
    }

    fn err<T>(&self, msg: &'static str) -> Result<T, XmlError> {
        Err(XmlError { offset: self.pos, msg })
    }

    fn find(&self, pat: &str) -> Option<usize> {
        self.s.get(self.pos..).and_then(|t| t.find(pat)).map(|i| i + self.pos)
    }

    fn pop_element(&mut self) {
        let depth = self.open.len();
        while self.bindings.last().is_some_and(|b| b.depth == depth) {
            self.bindings.pop();
        }
        self.open.pop();
    }

    fn resolve(&self, prefix: &str) -> Ns {
        if prefix == "xml" {
            return Ns::Xml;
        }
        for b in self.bindings.iter().rev() {
            if b.prefix == prefix {
                return b.ns;
            }
        }
        if prefix.is_empty() { Ns::None } else { Ns::Unbound }
    }

    /// The next event, or `None` at the end of the document.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Event<'a>>, XmlError> {
        if self.pending_end {
            self.pending_end = false;
            self.pop_element();
            return Ok(Some(Event::End));
        }
        loop {
            if self.pos >= self.b.len() {
                if !self.open.is_empty() {
                    return self.err("document ends inside an element");
                }
                if !self.seen_root {
                    return self.err("no root element");
                }
                return Ok(None);
            }
            if self.b[self.pos] != b'<' {
                let start = self.pos;
                let end = self.find("<").unwrap_or(self.b.len());
                self.pos = end;
                let raw = &self.s[start..end];
                if self.open.is_empty() {
                    if raw.bytes().all(is_ws) {
                        continue;
                    }
                    self.pos = start;
                    return self.err("text outside the root element");
                }
                let t = decode(raw, start)?;
                return Ok(Some(Event::Text(t)));
            }
            let rest = &self.b[self.pos..];
            if rest.starts_with(b"<?") {
                match self.find("?>") {
                    Some(e) => self.pos = e + 2,
                    None => return self.err("unterminated processing instruction"),
                }
                continue;
            }
            if rest.starts_with(b"<!--") {
                self.pos += 4;
                match self.find("-->") {
                    Some(e) => self.pos = e + 3,
                    None => return self.err("unterminated comment"),
                }
                continue;
            }
            if rest.starts_with(b"<![CDATA[") {
                if self.open.is_empty() {
                    return self.err("CDATA outside the root element");
                }
                let start = self.pos + 9;
                self.pos = start;
                match self.find("]]>") {
                    Some(e) => {
                        self.pos = e + 3;
                        let raw = &self.s[start..e];
                        let t = if raw.contains('\r') { Cow::Owned(eol(raw)) } else { Cow::Borrowed(raw) };
                        return Ok(Some(Event::Text(t)));
                    }
                    None => return self.err("unterminated CDATA section"),
                }
            }
            if rest.starts_with(b"<!DOCTYPE") {
                if self.seen_root {
                    return self.err("DOCTYPE after the root element");
                }
                self.skip_doctype()?;
                continue;
            }
            if rest.starts_with(b"<!") {
                return self.err("unknown markup declaration");
            }
            if rest.starts_with(b"</") {
                self.pos += 2;
                let start = self.pos;
                while self.pos < self.b.len() && !is_name_end(self.b[self.pos]) {
                    self.pos += 1;
                }
                let name = &self.s[start..self.pos];
                while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
                    self.pos += 1;
                }
                if self.pos >= self.b.len() || self.b[self.pos] != b'>' {
                    return self.err("malformed end tag");
                }
                self.pos += 1;
                match self.open.last() {
                    Some(open) if *open == name => {}
                    Some(_) => {
                        self.pos = start;
                        return self.err("end tag does not match the open element");
                    }
                    None => return self.err("end tag with no open element"),
                }
                self.pop_element();
                return Ok(Some(Event::End));
            }
            return self.start_tag().map(Some);
        }
    }

    fn skip_doctype(&mut self) -> Result<(), XmlError> {
        // <!DOCTYPE name ... [ internal subset ] >; quotes may hold brackets.
        let mut depth = 0usize;
        let mut quote = 0u8;
        self.pos += 9;
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            self.pos += 1;
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
                continue;
            }
            match c {
                b'"' | b'\'' => quote = c,
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b'>' if depth == 0 => return Ok(()),
                _ => {}
            }
        }
        self.err("unterminated DOCTYPE")
    }

    fn start_tag(&mut self) -> Result<Event<'a>, XmlError> {
        if self.open.is_empty() && self.seen_root {
            return self.err("second root element");
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.b.len() && !is_name_end(self.b[self.pos]) {
            self.pos += 1;
        }
        let qname = &self.s[start..self.pos];
        if qname.is_empty() {
            return self.err("missing element name");
        }
        if self.open.len() >= MAX_DEPTH {
            return self.err("elements nested deeper than the limit");
        }
        self.open.push(qname);
        self.seen_root = true;
        let depth = self.open.len();
        self.attrs.clear();
        // Raw attributes first: namespace declarations may follow the attributes they bind.
        let mut raw: Vec<(&'a str, Cow<'a, str>)> = Vec::new();
        let empty;
        loop {
            let had_ws = self.pos < self.b.len() && is_ws(self.b[self.pos]);
            while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
                self.pos += 1;
            }
            if self.pos >= self.b.len() {
                return self.err("document ends inside a start tag");
            }
            match self.b[self.pos] {
                b'>' => {
                    self.pos += 1;
                    empty = false;
                    break;
                }
                b'/' => {
                    if self.b.get(self.pos + 1) != Some(&b'>') {
                        return self.err("malformed empty-element tag");
                    }
                    self.pos += 2;
                    empty = true;
                    break;
                }
                _ => {}
            }
            if !had_ws {
                return self.err("attributes must be separated by white space");
            }
            if raw.len() >= MAX_ATTRS {
                return self.err("more attributes than the limit");
            }
            let a0 = self.pos;
            while self.pos < self.b.len() && !is_name_end(self.b[self.pos]) {
                self.pos += 1;
            }
            let name = &self.s[a0..self.pos];
            if name.is_empty() {
                return self.err("malformed attribute");
            }
            while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
                self.pos += 1;
            }
            if self.b.get(self.pos) != Some(&b'=') {
                return self.err("attribute without a value");
            }
            self.pos += 1;
            while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
                self.pos += 1;
            }
            let q = match self.b.get(self.pos) {
                Some(&c @ (b'"' | b'\'')) => c,
                _ => return self.err("attribute value is not quoted"),
            };
            self.pos += 1;
            let v0 = self.pos;
            while self.pos < self.b.len() && self.b[self.pos] != q {
                if self.b[self.pos] == b'<' {
                    return self.err("'<' in an attribute value");
                }
                self.pos += 1;
            }
            if self.pos >= self.b.len() {
                return self.err("unterminated attribute value");
            }
            let value = decode_attr(&self.s[v0..self.pos], v0)?;
            self.pos += 1;
            raw.push((name, value));
        }
        let dup = if raw.len() <= 16 {
            (1..raw.len()).any(|i| raw[..i].iter().any(|(n, _)| *n == raw[i].0))
        } else {
            let mut names: Vec<&str> = raw.iter().map(|(n, _)| *n).collect();
            names.sort_unstable();
            names.windows(2).any(|w| w[0] == w[1])
        };
        if dup {
            return self.err("an attribute given twice");
        }
        for (name, value) in &raw {
            if *name == "xmlns" {
                self.bindings.push(Binding { prefix: "", ns: Ns::of(value), depth });
            } else if let Some(p) = name.strip_prefix("xmlns:") {
                self.bindings.push(Binding { prefix: p, ns: Ns::of(value), depth });
            }
        }
        for (name, value) in raw {
            if name == "xmlns" || name.starts_with("xmlns:") {
                continue;
            }
            let (ns, local) = match name.split_once(':') {
                Some((p, l)) => (self.resolve(p), l),
                None => (Ns::None, name),
            };
            self.attrs.push(Attr { ns, local, value });
        }
        let (ns, local) = match qname.split_once(':') {
            Some((p, l)) => (self.resolve(p), l),
            None => (self.resolve(""), qname),
        };
        self.pending_end = empty;
        Ok(Event::Start { ns, local })
    }
}

fn eol(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\r' {
            if it.peek() == Some(&'\n') {
                it.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

fn char_ok(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

/// Replaces entity and character references; normalizes line ends.
fn decode(raw: &str, at: usize) -> Result<Cow<'_, str>, XmlError> {
    if !raw.contains('&') && !raw.contains('\r') {
        return Ok(Cow::Borrowed(raw));
    }
    let raw: Cow<str> = if raw.contains('\r') { Cow::Owned(eol(raw)) } else { Cow::Borrowed(raw) };
    if !raw.contains('&') {
        return Ok(Cow::Owned(raw.into_owned()));
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest: &str = &raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(semi) = rest.find(';') else {
            return Err(XmlError { offset: at, msg: "'&' without a reference" });
        };
        let name = &rest[..semi];
        rest = &rest[semi + 1..];
        match name {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "apos" => out.push('\''),
            "quot" => out.push('"'),
            _ => {
                let code = if let Some(h) = name.strip_prefix("#x") {
                    u32::from_str_radix(h, 16).ok().filter(|_| !h.is_empty() && h.len() <= 8)
                } else if let Some(d) = name.strip_prefix('#') {
                    if d.bytes().all(|c| c.is_ascii_digit()) && !d.is_empty() && d.len() <= 10 {
                        d.parse::<u32>().ok()
                    } else {
                        None
                    }
                } else {
                    return Err(XmlError { offset: at, msg: "reference to an undeclared entity" });
                };
                match code.filter(|&c| char_ok(c)).and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => return Err(XmlError { offset: at, msg: "character reference to a character XML forbids" }),
                }
            }
        }
    }
    out.push_str(rest);
    Ok(Cow::Owned(out))
}

/// Attribute values: references replaced, and literal tab, CR and LF become spaces.
fn decode_attr(raw: &str, at: usize) -> Result<Cow<'_, str>, XmlError> {
    let needs_ws = raw.bytes().any(|c| matches!(c, b'\t' | b'\n' | b'\r'));
    if !needs_ws {
        return decode(raw, at);
    }
    // Normalize literal white space first (\r\n counts once), then references,
    // so that &#10; survives as a line feed.
    let mut lit = String::with_capacity(raw.len());
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                lit.push(' ');
            }
            '\n' | '\t' => lit.push(' '),
            c => lit.push(c),
        }
    }
    Ok(Cow::Owned(decode(&lit, at)?.into_owned()))
}

/// Index of a node in a [`Dom`].
pub type NodeId = u32;
const NONE: NodeId = u32::MAX;

/// A node: an element (`local` non-empty) or a text node (`local` empty).
#[derive(Clone, Debug)]
pub struct Node<'a> {
    /// Namespace of an element.
    pub ns: Ns,
    /// Local name of an element; empty for a text node.
    pub local: &'a str,
    /// Text of a text node.
    pub text: Cow<'a, str>,
    attr0: u32,
    attr_n: u32,
    first: NodeId,
    last: NodeId,
    next: NodeId,
}

/// A parsed part: nodes in document order, the root at index 0.
pub struct Dom<'a> {
    nodes: Vec<Node<'a>>,
    attrs: Vec<Attr<'a>>,
}

impl<'a> Dom<'a> {
    /// Parses a whole part.
    pub fn parse(s: &'a str) -> Result<Dom<'a>, XmlError> {
        let mut r = Reader::new(s)?;
        let mut dom = Dom { nodes: Vec::new(), attrs: Vec::new() };
        let mut stack: Vec<NodeId> = Vec::new();
        while let Some(ev) = r.next()? {
            match ev {
                Event::Start { ns, local } => {
                    let id = dom.nodes.len() as NodeId;
                    let attr0 = dom.attrs.len() as u32;
                    dom.attrs.extend(r.attrs().iter().cloned());
                    dom.nodes.push(Node {
                        ns,
                        local,
                        text: Cow::Borrowed(""),
                        attr0,
                        attr_n: r.attrs().len() as u32,
                        first: NONE,
                        last: NONE,
                        next: NONE,
                    });
                    if let Some(&p) = stack.last() {
                        dom.link(p, id);
                    }
                    stack.push(id);
                }
                Event::End => {
                    stack.pop();
                }
                Event::Text(t) => {
                    let Some(&p) = stack.last() else { continue };
                    let id = dom.nodes.len() as NodeId;
                    dom.nodes.push(Node {
                        ns: Ns::None,
                        local: "",
                        text: t,
                        attr0: 0,
                        attr_n: 0,
                        first: NONE,
                        last: NONE,
                        next: NONE,
                    });
                    dom.link(p, id);
                }
            }
        }
        Ok(dom)
    }

    fn link(&mut self, parent: NodeId, child: NodeId) {
        let p = &mut self.nodes[parent as usize];
        if p.last == NONE {
            p.first = child;
        } else {
            let last = p.last;
            self.nodes[last as usize].next = child;
        }
        self.nodes[parent as usize].last = child;
    }

    /// The root element.
    pub fn root(&self) -> NodeId {
        0
    }

    /// A node.
    pub fn node(&self, id: NodeId) -> &Node<'a> {
        &self.nodes[id as usize]
    }

    /// Whether `id` is the element `ns:local`.
    pub fn is(&self, id: NodeId, ns: Ns, local: &str) -> bool {
        let n = &self.nodes[id as usize];
        n.ns == ns && n.local == local
    }

    /// Whether `id` is a text node.
    pub fn is_text(&self, id: NodeId) -> bool {
        self.nodes[id as usize].local.is_empty()
    }

    /// Children of `id`, in order.
    pub fn children(&self, id: NodeId) -> Children<'_, 'a> {
        Children { dom: self, next: self.nodes[id as usize].first }
    }

    /// The first child element `ns:local`.
    pub fn child(&self, id: NodeId, ns: Ns, local: &str) -> Option<NodeId> {
        self.children(id).find(|&c| self.is(c, ns, local))
    }

    /// Attributes of an element.
    pub fn attrs(&self, id: NodeId) -> &[Attr<'a>] {
        let n = &self.nodes[id as usize];
        &self.attrs[n.attr0 as usize..(n.attr0 + n.attr_n) as usize]
    }

    /// The value of attribute `ns:local`.
    pub fn attr(&self, id: NodeId, ns: Ns, local: &str) -> Option<&str> {
        self.attrs(id).iter().find(|a| a.ns == ns && a.local == local).map(|a| &*a.value)
    }

    /// All text below `id`, concatenated.
    pub fn text(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.text_into(id, &mut out, 0);
        out
    }

    fn text_into(&self, id: NodeId, out: &mut String, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in self.children(id) {
            if self.is_text(c) {
                out.push_str(&self.nodes[c as usize].text);
            } else {
                self.text_into(c, out, depth + 1);
            }
        }
    }
}

/// Iterator over the children of a node.
pub struct Children<'d, 'a> {
    dom: &'d Dom<'a>,
    next: NodeId,
}

impl Iterator for Children<'_, '_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        if self.next == NONE {
            return None;
        }
        let id = self.next;
        self.next = self.dom.nodes[id as usize].next;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_and_entities() {
        let s = "<?xml version='1.0'?><!DOCTYPE x [<!ENTITY e 'boom'>]><a:r xmlns:a='urn:oasis:names:tc:opendocument:xmlns:text:1.0' xmlns='http://schemas.openxmlformats.org/wordprocessingml/2006/main'><t a:x='1&amp;&#x41;&#10;'>x&lt;y<![CDATA[<z>]]></t><!-- c --></a:r>";
        let d = Dom::parse(s).unwrap();
        assert!(d.is(0, Ns::Text, "r"));
        let t = d.children(0).next().unwrap();
        assert!(d.is(t, Ns::W, "t"));
        assert_eq!(d.attr(t, Ns::Text, "x"), Some("1&A\n"));
        assert_eq!(d.text(t), "x<y<z>");
        assert!(Dom::parse("<a>&e;</a>").is_err());
        assert!(Dom::parse("<a><b></a></b>").is_err());
        assert!(Dom::parse("<a>&#0;</a>").is_err());
        assert!(Dom::parse("<a/><b/>").is_err());
    }

    #[test]
    fn depth_limit() {
        let mut s = String::new();
        for _ in 0..MAX_DEPTH + 1 {
            s.push_str("<a>");
        }
        assert_eq!(Dom::parse(&s).err().unwrap().msg, "elements nested deeper than the limit");
    }
}
