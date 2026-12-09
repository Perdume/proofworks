//! A strict XML 1.0 + Namespaces tokenizer for Office Open XML parts.
//!
//! * Pull reader ([`Reader`]): start tags (with attributes in any order, namespace
//!   prefixes resolved to URIs), end tags, text, CDATA, comments, processing
//!   instructions. `<a/>` gives a start and a matching end event, so consumers
//!   track depth one way.
//! * Every event carries its byte span in the source, so a part can be edited in
//!   place ([`Edits`]) without re-serialising anything else in it.
//! * Only the five predefined entities and character references are accepted; a
//!   document type declaration is an error (OOXML forbids them, and refusing them
//!   rules out entity expansion bombs).
//! * Depth, attribute and namespace-binding counts are bounded ([`Limits`]); no
//!   input makes the reader panic, and its cost is linear in the input.
//! * [`parse`] builds a small owned tree for parts that are read as a whole.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Namespace URIs the scanner looks for.
pub mod ns {
    pub const XML: &str = "http://www.w3.org/XML/1998/namespace";
    pub const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
    /// SpreadsheetML, transitional.
    pub const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    /// SpreadsheetML, strict.
    pub const SML_STRICT: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";
    pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    pub const R_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
    pub const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    pub const PKG_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
    pub const CORE: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
    pub const DC: &str = "http://purl.org/dc/elements/1.1/";
    pub const DCTERMS: &str = "http://purl.org/dc/terms/";
    pub const EXT_PROPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
    pub const EXT_PROPS_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/extendedProperties";
    pub const CUSTOM_PROPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
    pub const CUSTOM_PROPS_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/customProperties";
    pub const VT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
    pub const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    pub const A_STRICT: &str = "http://purl.oclc.org/ooxml/drawingml/main";
    pub const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
    pub const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
    pub const TC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
    pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    pub const W_STRICT: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
    pub const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    pub const P_STRICT: &str = "http://purl.oclc.org/ooxml/presentationml/main";
}

/// Bounds that keep hostile input cheap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Deepest element nesting accepted.
    pub max_depth: usize,
    /// Most attributes on one element.
    pub max_attrs: usize,
    /// Most namespace bindings in scope at once.
    pub max_bindings: usize,
    /// Most nodes [`parse`] builds into a tree.
    pub max_nodes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: 256, max_attrs: 1024, max_bindings: 4096, max_nodes: 4_000_000 }
    }
}

/// What went wrong, and where (byte offset into the source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub pos: usize,
    pub kind: ErrorKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The bytes are not UTF-8 (UTF-16 parts are converted before reading).
    InvalidUtf8,
    /// A character XML does not allow (most control characters, U+FFFE, U+FFFF).
    InvalidChar,
    UnexpectedEof,
    /// Malformed markup; the text says which construct.
    Syntax(&'static str),
    /// `</b>` closing `<a>`.
    MismatchedEnd,
    /// `&name;` other than the five predefined entities.
    UnknownEntity,
    /// `&#...;` that is not a character XML allows.
    InvalidCharRef,
    /// A prefix with no `xmlns:prefix` in scope, or a reserved binding misused.
    Namespace,
    DuplicateAttr,
    /// `<!DOCTYPE`: refused.
    Doctype,
    /// No root element, or content after it.
    Structure,
    /// A [`Limits`] bound was hit.
    Limit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            ErrorKind::InvalidUtf8 => "not UTF-8",
            ErrorKind::InvalidChar => "character not allowed in XML",
            ErrorKind::UnexpectedEof => "unexpected end of input",
            ErrorKind::Syntax(s) => s,
            ErrorKind::MismatchedEnd => "end tag does not match start tag",
            ErrorKind::UnknownEntity => "unknown entity",
            ErrorKind::InvalidCharRef => "invalid character reference",
            ErrorKind::Namespace => "namespace error",
            ErrorKind::DuplicateAttr => "duplicate attribute",
            ErrorKind::Doctype => "document type declarations are not allowed",
            ErrorKind::Structure => "not exactly one root element",
            ErrorKind::Limit => "size limit exceeded",
        };
        write!(f, "byte {}: {}", self.pos, what)
    }
}

fn err<T>(pos: usize, kind: ErrorKind) -> Result<T, Error> {
    Err(Error { pos, kind })
}

/// An attribute as written; [`Attr::value`] decodes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr<'a> {
    pub prefix: &'a str,
    pub local: &'a str,
    /// Namespace URI; empty for unprefixed attributes.
    pub ns: Cow<'a, str>,
    /// The value between the quotes, undecoded.
    pub raw: &'a str,
    /// Byte span of the value between the quotes.
    pub value_start: usize,
    pub value_end: usize,
    /// Byte span of the whole `name="value"`.
    pub start: usize,
    pub end: usize,
}

impl<'a> Attr<'a> {
    /// The value with references resolved and whitespace normalised as XML requires.
    pub fn value(&self) -> Cow<'a, str> {
        unescape(self.raw, true)
    }
}

/// A start tag. Self-closing tags have `empty` set and are followed by an [`End`]
/// with `synthetic` set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag<'a> {
    pub prefix: &'a str,
    pub local: &'a str,
    pub ns: Cow<'a, str>,
    pub attrs: Vec<Attr<'a>>,
    pub empty: bool,
    /// Byte span of `<...>` or `<.../>`.
    pub start: usize,
    pub end: usize,
}

impl<'a> Tag<'a> {
    /// `ns:local` match.
    pub fn is(&self, ns: &str, local: &str) -> bool {
        self.local == local && self.ns == ns
    }
    /// Decoded value of the unprefixed attribute `local`.
    pub fn attr(&self, local: &str) -> Option<Cow<'a, str>> {
        self.attrs.iter().find(|a| a.prefix.is_empty() && a.local == local).map(Attr::value)
    }
    /// Decoded value of the attribute `{ns}local`.
    pub fn attr_ns(&self, ns: &str, local: &str) -> Option<Cow<'a, str>> {
        self.attrs.iter().find(|a| a.local == local && a.ns == ns).map(Attr::value)
    }
    /// The attribute itself (spans included).
    pub fn find_attr(&self, local: &str) -> Option<&Attr<'a>> {
        self.attrs.iter().find(|a| a.prefix.is_empty() && a.local == local)
    }
    pub fn find_attr_ns(&self, ns: &str, local: &str) -> Option<&Attr<'a>> {
        self.attrs.iter().find(|a| a.local == local && a.ns == ns)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End<'a> {
    pub prefix: &'a str,
    pub local: &'a str,
    pub ns: Cow<'a, str>,
    /// Byte span of `</...>`; for a synthetic end, the empty span at the end of the
    /// self-closing tag.
    pub start: usize,
    pub end: usize,
    pub synthetic: bool,
}

impl End<'_> {
    pub fn is(&self, ns: &str, local: &str) -> bool {
        self.local == local && self.ns == ns
    }
}

/// Character data. `raw` is undecoded (references intact); `cdata` marks a CDATA
/// section, whose `raw` is the content between `<![CDATA[` and `]]>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text<'a> {
    pub raw: &'a str,
    pub cdata: bool,
    /// Byte span of the whole construct (`<![CDATA[...]]>` included).
    pub start: usize,
    pub end: usize,
}

impl<'a> Text<'a> {
    pub fn decode(&self) -> Cow<'a, str> {
        if self.cdata { normalize_newlines(self.raw) } else { unescape(self.raw, false) }
    }
    pub fn is_whitespace(&self) -> bool {
        self.raw.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// `<?xml ...?>` at the very start.
    Decl {
        start: usize,
        end: usize,
    },
    Start(Tag<'a>),
    End(End<'a>),
    Text(Text<'a>),
    Comment {
        start: usize,
        end: usize,
    },
    Pi {
        target: &'a str,
        start: usize,
        end: usize,
    },
}

#[derive(Clone, Debug)]
struct Binding<'a> {
    prefix: &'a str,
    uri: Cow<'a, str>,
}

#[derive(Clone, Copy, Debug)]
struct Open<'a> {
    qname: &'a str,
    marks: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Prolog,
    Root,
    Epilog,
}

/// Pull reader over one XML document.
pub struct Reader<'a> {
    src: &'a str,
    b: &'a [u8],
    pos: usize,
    limits: Limits,
    stack: Vec<Open<'a>>,
    bindings: Vec<Binding<'a>>,
    pending: Option<End<'a>>,
    phase: Phase,
    failed: bool,
}

/// Turn the bytes of a part into text: UTF-8 (with or without a BOM) as is,
/// UTF-16 (with a BOM) converted. Returns the text and whether it was converted.
pub fn decode_part(bytes: &[u8]) -> Result<(Cow<'_, str>, bool), Error> {
    if bytes.len() >= 2 && (bytes[..2] == [0xFF, 0xFE] || bytes[..2] == [0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
        if (bytes.len() - 2) % 2 != 0 {
            return err(bytes.len(), ErrorKind::InvalidUtf8);
        }
        let mut s = String::with_capacity(bytes.len());
        for c in char::decode_utf16(units) {
            match c {
                Ok(c) => s.push(c),
                Err(_) => return err(0, ErrorKind::InvalidUtf8),
            }
        }
        return Ok((Cow::Owned(s), true));
    }
    let body = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { &bytes[3..] } else { bytes };
    match core::str::from_utf8(body) {
        Ok(s) => Ok((Cow::Borrowed(s), false)),
        Err(e) => err(e.valid_up_to() + (bytes.len() - body.len()), ErrorKind::InvalidUtf8),
    }
}

/// Byte offset of the text [`decode_part`] returns, inside the original bytes
/// (3 when a UTF-8 BOM was skipped). Only meaningful when nothing was converted.
pub fn bom_len(bytes: &[u8]) -> usize {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 }
}

fn is_xml_char_byte_ok(b: &[u8], i: usize) -> bool {
    let c = b[i];
    if c < 0x20 {
        return matches!(c, b'\t' | b'\n' | b'\r');
    }
    // U+FFFE and U+FFFF are EF BF BE / EF BF BF.
    !(c == 0xEF && i + 2 < b.len() && b[i + 1] == 0xBF && (b[i + 2] == 0xBE || b[i + 2] == 0xBF))
}

fn is_name_start(c: char) -> bool {
    matches!(c, ':' | 'A'..='Z' | '_' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}'
        | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}'
        | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}'
        | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn split_qname(q: &str) -> Option<(&str, &str)> {
    match q.find(':') {
        None => Some(("", q)),
        Some(i) => {
            let (p, l) = (&q[..i], &q[i + 1..]);
            if p.is_empty() || l.is_empty() || l.contains(':') {
                return None;
            }
            let ok_start = |s: &str| s.chars().next().is_some_and(|c| c != ':' && is_name_start(c));
            if !ok_start(l) {
                return None;
            }
            Some((p, l))
        }
    }
}

impl<'a> Reader<'a> {
    pub fn new(src: &'a str) -> Self {
        Self::with_limits(src, Limits::default())
    }

    pub fn with_limits(src: &'a str, limits: Limits) -> Self {
        Reader {
            src,
            b: src.as_bytes(),
            pos: 0,
            limits,
            stack: Vec::new(),
            bindings: Vec::new(),
            pending: None,
            phase: Phase::Prolog,
            failed: false,
        }
    }

    /// Element nesting depth at the reader's position (1 inside the root).
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn source(&self) -> &'a str {
        self.src
    }

    /// The next event, `None` at a well-formed end, or the first error (after which
    /// the reader only returns that error kind again).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Event<'a>>, Error> {
        if self.failed {
            return err(self.pos, ErrorKind::Syntax("reader already failed"));
        }
        let r = self.step();
        if r.is_err() {
            self.failed = true;
        }
        r
    }

    fn step(&mut self) -> Result<Option<Event<'a>>, Error> {
        if let Some(end) = self.pending.take() {
            self.close_scope();
            return Ok(Some(Event::End(end)));
        }
        loop {
            if self.pos >= self.b.len() {
                return match self.phase {
                    Phase::Epilog => Ok(None),
                    Phase::Prolog => err(self.pos, ErrorKind::Structure),
                    Phase::Root => err(self.pos, ErrorKind::UnexpectedEof),
                };
            }
            if self.b[self.pos] != b'<' {
                let start = self.pos;
                let end = self.scan_text()?;
                if self.phase == Phase::Root {
                    return Ok(Some(Event::Text(Text { raw: &self.src[start..end], cdata: false, start, end })));
                }
                if !self.b[start..end].iter().all(|&c| is_ws(c)) {
                    return err(start, ErrorKind::Structure);
                }
                continue;
            }
            let rest = &self.b[self.pos..];
            if rest.starts_with(b"<?") {
                return self.pi().map(Some);
            }
            if rest.starts_with(b"<!--") {
                return self.comment().map(Some);
            }
            if rest.starts_with(b"<![CDATA[") {
                if self.phase != Phase::Root {
                    return err(self.pos, ErrorKind::Structure);
                }
                return self.cdata().map(Some);
            }
            if rest.starts_with(b"<!DOCTYPE") {
                return err(self.pos, ErrorKind::Doctype);
            }
            if rest.starts_with(b"<!") {
                return err(self.pos, ErrorKind::Syntax("markup declaration"));
            }
            if rest.starts_with(b"</") {
                return self.end_tag().map(Some);
            }
            if self.phase == Phase::Epilog {
                return err(self.pos, ErrorKind::Structure);
            }
            return self.start_tag().map(Some);
        }
    }

    fn check_chars(&self, from: usize, to: usize) -> Result<(), Error> {
        for i in from..to {
            if !is_xml_char_byte_ok(self.b, i) {
                return err(i, ErrorKind::InvalidChar);
            }
        }
        Ok(())
    }

    /// Text up to the next `<`; validates references, characters and `]]>`.
    fn scan_text(&mut self) -> Result<usize, Error> {
        let start = self.pos;
        let mut i = start;
        while i < self.b.len() && self.b[i] != b'<' {
            match self.b[i] {
                b'&' => i = check_reference(self.b, i)?,
                b']' if self.b[i..].starts_with(b"]]>") => return err(i, ErrorKind::Syntax("]]> in text")),
                _ => {
                    if !is_xml_char_byte_ok(self.b, i) {
                        return err(i, ErrorKind::InvalidChar);
                    }
                    i += 1;
                }
            }
        }
        self.pos = i;
        Ok(i)
    }

    fn find(&self, from: usize, pat: &[u8]) -> Option<usize> {
        if pat.is_empty() || from > self.b.len() {
            return None;
        }
        self.b[from..].windows(pat.len()).position(|w| w == pat).map(|p| from + p)
    }

    fn pi(&mut self) -> Result<Event<'a>, Error> {
        let start = self.pos;
        let name_end = self.name_at(start + 2).ok_or(Error { pos: start + 2, kind: ErrorKind::Syntax("PI target") })?;
        let target = &self.src[start + 2..name_end];
        let close = self.find(name_end, b"?>").ok_or(Error { pos: start, kind: ErrorKind::UnexpectedEof })?;
        if close > name_end && !is_ws(self.b[name_end]) {
            return err(name_end, ErrorKind::Syntax("PI target"));
        }
        if target.contains(':') {
            return err(start, ErrorKind::Namespace);
        }
        self.check_chars(name_end, close)?;
        let end = close + 2;
        if target.eq_ignore_ascii_case("xml") {
            if target != "xml" || start != 0 {
                return err(start, ErrorKind::Syntax("misplaced XML declaration"));
            }
            check_decl(&self.b[name_end..close])
                .map_err(|_| Error { pos: start, kind: ErrorKind::Syntax("XML declaration") })?;
            self.pos = end;
            return Ok(Event::Decl { start, end });
        }
        self.pos = end;
        Ok(Event::Pi { target, start, end })
    }

    fn comment(&mut self) -> Result<Event<'a>, Error> {
        let start = self.pos;
        let dashes = self.find(start + 4, b"--").ok_or(Error { pos: start, kind: ErrorKind::UnexpectedEof })?;
        if self.b.get(dashes + 2) != Some(&b'>') {
            return err(dashes, ErrorKind::Syntax("-- in comment"));
        }
        self.check_chars(start + 4, dashes)?;
        self.pos = dashes + 3;
        Ok(Event::Comment { start, end: self.pos })
    }

    fn cdata(&mut self) -> Result<Event<'a>, Error> {
        let start = self.pos;
        let body = start + 9;
        let close = self.find(body, b"]]>").ok_or(Error { pos: start, kind: ErrorKind::UnexpectedEof })?;
        self.check_chars(body, close)?;
        self.pos = close + 3;
        Ok(Event::Text(Text { raw: &self.src[body..close], cdata: true, start, end: self.pos }))
    }

    /// End of the XML name starting at `at`, if one starts there.
    fn name_at(&self, at: usize) -> Option<usize> {
        let s = self.src.get(at..)?;
        let mut it = s.char_indices();
        let (_, c) = it.next()?;
        if !is_name_start(c) {
            return None;
        }
        for (i, c) in it {
            if !is_name_char(c) {
                return Some(at + i);
            }
        }
        Some(self.b.len())
    }

    fn skip_ws(&mut self) -> bool {
        let s = self.pos;
        while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
            self.pos += 1;
        }
        self.pos > s
    }

    fn lookup(&self, prefix: &str, pos: usize) -> Result<Cow<'a, str>, Error> {
        if prefix == "xml" {
            return Ok(Cow::Borrowed(ns::XML));
        }
        if prefix == "xmlns" {
            return err(pos, ErrorKind::Namespace);
        }
        for b in self.bindings.iter().rev() {
            if b.prefix == prefix {
                if b.uri.is_empty() && !prefix.is_empty() {
                    break;
                }
                return Ok(b.uri.clone());
            }
        }
        if prefix.is_empty() { Ok(Cow::Borrowed("")) } else { err(pos, ErrorKind::Namespace) }
    }

    fn start_tag(&mut self) -> Result<Event<'a>, Error> {
        let start = self.pos;
        let name_end =
            self.name_at(start + 1).ok_or(Error { pos: start + 1, kind: ErrorKind::Syntax("element name") })?;
        let qname = &self.src[start + 1..name_end];
        self.pos = name_end;
        // (qname, raw value, value span, attr span)
        let mut raw_attrs: Vec<(&'a str, &'a str, usize, usize, usize, usize)> = Vec::new();
        let empty;
        loop {
            let had_ws = self.skip_ws();
            match self.b.get(self.pos) {
                None => return err(self.pos, ErrorKind::UnexpectedEof),
                Some(b'>') => {
                    self.pos += 1;
                    empty = false;
                    break;
                }
                Some(b'/') => {
                    if self.b.get(self.pos + 1) != Some(&b'>') {
                        return err(self.pos, ErrorKind::Syntax("/ in tag"));
                    }
                    self.pos += 2;
                    empty = true;
                    break;
                }
                Some(_) => {}
            }
            if !had_ws {
                return err(self.pos, ErrorKind::Syntax("missing space before attribute"));
            }
            let a_start = self.pos;
            let a_end =
                self.name_at(a_start).ok_or(Error { pos: a_start, kind: ErrorKind::Syntax("attribute name") })?;
            let a_name = &self.src[a_start..a_end];
            self.pos = a_end;
            self.skip_ws();
            if self.b.get(self.pos) != Some(&b'=') {
                return err(
                    self.pos,
                    if self.pos >= self.b.len() { ErrorKind::UnexpectedEof } else { ErrorKind::Syntax("expected =") },
                );
            }
            self.pos += 1;
            self.skip_ws();
            let q = match self.b.get(self.pos) {
                Some(&q @ (b'"' | b'\'')) => q,
                None => return err(self.pos, ErrorKind::UnexpectedEof),
                Some(_) => return err(self.pos, ErrorKind::Syntax("unquoted attribute value")),
            };
            let v_start = self.pos + 1;
            let mut i = v_start;
            loop {
                match self.b.get(i) {
                    None => return err(i, ErrorKind::UnexpectedEof),
                    Some(&c) if c == q => break,
                    Some(b'<') => return err(i, ErrorKind::Syntax("< in attribute value")),
                    Some(b'&') => i = check_reference(self.b, i)?,
                    Some(_) => {
                        if !is_xml_char_byte_ok(self.b, i) {
                            return err(i, ErrorKind::InvalidChar);
                        }
                        i += 1;
                    }
                }
            }
            self.pos = i + 1;
            if raw_attrs.len() >= self.limits.max_attrs {
                return err(a_start, ErrorKind::Limit);
            }
            if raw_attrs.iter().any(|a| a.0 == a_name) {
                return err(a_start, ErrorKind::DuplicateAttr);
            }
            raw_attrs.push((a_name, &self.src[v_start..i], v_start, i, a_start, self.pos));
        }
        let end = self.pos;
        if self.stack.len() >= self.limits.max_depth {
            return err(start, ErrorKind::Limit);
        }
        if self.phase == Phase::Epilog {
            return err(start, ErrorKind::Structure);
        }
        // Namespace declarations first.
        let marks = self.bindings.len();
        for &(name, raw, _, _, a_start, _) in &raw_attrs {
            let prefix = if name == "xmlns" {
                ""
            } else if let Some(p) = name.strip_prefix("xmlns:") {
                if p.is_empty() || p.contains(':') {
                    return err(a_start, ErrorKind::Namespace);
                }
                p
            } else {
                continue;
            };
            let uri = unescape(raw, true);
            if prefix == "xmlns" || (prefix == "xml") != (uri == ns::XML) || uri == ns::XMLNS {
                return err(a_start, ErrorKind::Namespace);
            }
            if !prefix.is_empty() && uri.is_empty() {
                return err(a_start, ErrorKind::Namespace);
            }
            if self.bindings.len() >= self.limits.max_bindings {
                return err(a_start, ErrorKind::Limit);
            }
            self.bindings.push(Binding { prefix, uri });
        }
        let (prefix, local) = split_qname(qname).ok_or(Error { pos: start, kind: ErrorKind::Namespace })?;
        let ns_uri = self.lookup(prefix, start)?;
        let mut attrs = Vec::with_capacity(raw_attrs.len());
        for &(name, raw, v_start, v_end, a_start, a_end) in &raw_attrs {
            let (p, l) = split_qname(name).ok_or(Error { pos: a_start, kind: ErrorKind::Namespace })?;
            let a_ns = if p == "xmlns" || (p.is_empty() && l == "xmlns") {
                Cow::Borrowed(ns::XMLNS)
            } else if p.is_empty() {
                Cow::Borrowed("")
            } else {
                self.lookup(p, a_start)?
            };
            if !p.is_empty() && attrs.iter().any(|a: &Attr<'_>| a.local == l && a.ns == a_ns) {
                return err(a_start, ErrorKind::DuplicateAttr);
            }
            attrs.push(Attr {
                prefix: p,
                local: l,
                ns: a_ns,
                raw,
                value_start: v_start,
                value_end: v_end,
                start: a_start,
                end: a_end,
            });
        }
        // Unprefixed attributes are in no namespace; a prefixed one can still clash with
        // an unprefixed one only if both expand to the same name, which needs ns == "".
        self.stack.push(Open { qname, marks });
        self.phase = Phase::Root;
        if empty {
            self.pending = Some(End { prefix, local, ns: ns_uri.clone(), start: end, end, synthetic: true });
        }
        Ok(Event::Start(Tag { prefix, local, ns: ns_uri, attrs, empty, start, end }))
    }

    fn close_scope(&mut self) {
        if let Some(open) = self.stack.pop() {
            self.bindings.truncate(open.marks);
        }
        if self.stack.is_empty() {
            self.phase = Phase::Epilog;
        }
    }

    fn end_tag(&mut self) -> Result<Event<'a>, Error> {
        let start = self.pos;
        let name_end =
            self.name_at(start + 2).ok_or(Error { pos: start + 2, kind: ErrorKind::Syntax("end tag name") })?;
        let qname = &self.src[start + 2..name_end];
        self.pos = name_end;
        self.skip_ws();
        match self.b.get(self.pos) {
            Some(b'>') => self.pos += 1,
            None => return err(self.pos, ErrorKind::UnexpectedEof),
            Some(_) => return err(self.pos, ErrorKind::Syntax("end tag")),
        }
        let Some(open) = self.stack.last() else {
            return err(start, ErrorKind::Structure);
        };
        if open.qname != qname {
            return err(start, ErrorKind::MismatchedEnd);
        }
        let (prefix, local) = split_qname(qname).ok_or(Error { pos: start, kind: ErrorKind::Namespace })?;
        let ns_uri = self.lookup(prefix, start)?;
        let end = self.pos;
        self.close_scope();
        Ok(Event::End(End { prefix, local, ns: ns_uri, start, end, synthetic: false }))
    }

    /// Skip to the end of the element whose start tag was just returned. Returns the
    /// end event's span end.
    pub fn skip_element(&mut self) -> Result<usize, Error> {
        let depth = self.depth();
        loop {
            match self.next()? {
                None => return err(self.pos, ErrorKind::UnexpectedEof),
                Some(Event::End(e)) if self.depth() < depth => return Ok(e.end),
                Some(_) => {}
            }
        }
    }

    /// Concatenated decoded text of the element whose start tag was just returned,
    /// including text of nested elements; consumes through its end tag.
    pub fn read_text(&mut self) -> Result<String, Error> {
        let depth = self.depth();
        let mut out = String::new();
        loop {
            match self.next()? {
                None => return err(self.pos, ErrorKind::UnexpectedEof),
                Some(Event::End(_)) if self.depth() < depth => return Ok(out),
                Some(Event::Text(t)) => out.push_str(&t.decode()),
                Some(_) => {}
            }
        }
    }
}

fn check_decl(body: &[u8]) -> Result<(), ()> {
    // body is what follows "<?xml" up to "?>": VersionInfo EncodingDecl? SDDecl? S?
    let s = core::str::from_utf8(body).map_err(|_| ())?;
    let mut rest = s;
    let mut seen = 0u8;
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if trimmed.len() == rest.len() {
            return Err(());
        }
        rest = trimmed;
        let eq = rest.find('=').ok_or(())?;
        let name = rest[..eq].trim_end_matches([' ', '\t', '\r', '\n']);
        let after = rest[eq + 1..].trim_start_matches([' ', '\t', '\r', '\n']);
        let q = after.chars().next().ok_or(())?;
        if q != '"' && q != '\'' {
            return Err(());
        }
        let close = after[1..].find(q).ok_or(())?;
        let val = &after[1..1 + close];
        let order = match name {
            "version" => 1,
            "encoding" => 2,
            "standalone" => 3,
            _ => return Err(()),
        };
        if order <= seen || (seen == 0 && order != 1) {
            return Err(());
        }
        seen = order;
        let ok = match order {
            1 => val.len() >= 3 && val.starts_with("1.") && val[2..].bytes().all(|b| b.is_ascii_digit()),
            2 => {
                let mut it = val.bytes();
                it.next().is_some_and(|b| b.is_ascii_alphabetic())
                    && it.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            }
            _ => val == "yes" || val == "no",
        };
        if !ok {
            return Err(());
        }
        rest = &after[2 + close..];
    }
    if seen == 0 { Err(()) } else { Ok(()) }
}

/// Validate the reference starting at `b[i] == '&'`; returns the index after `;`.
fn check_reference(b: &[u8], i: usize) -> Result<usize, Error> {
    let semi = b[i..].iter().take(64).position(|&c| c == b';').map(|p| i + p);
    let Some(semi) = semi else {
        return err(i, ErrorKind::Syntax("& without ;"));
    };
    let name = &b[i + 1..semi];
    if let Some(num) = name.strip_prefix(b"#") {
        let v = if let Some(hex) = num.strip_prefix(b"x") { parse_num(hex, 16) } else { parse_num(num, 10) };
        match v.and_then(char::from_u32) {
            Some(c) if is_xml_char(c) => Ok(semi + 1),
            _ => err(i, ErrorKind::InvalidCharRef),
        }
    } else {
        match name {
            b"lt" | b"gt" | b"amp" | b"apos" | b"quot" => Ok(semi + 1),
            _ => {
                let valid_name = core::str::from_utf8(name).ok().is_some_and(|n| {
                    let mut it = n.chars();
                    it.next().is_some_and(is_name_start) && it.all(is_name_char)
                });
                err(i, if valid_name { ErrorKind::UnknownEntity } else { ErrorKind::Syntax("bad reference") })
            }
        }
    }
}

fn parse_num(d: &[u8], radix: u32) -> Option<u32> {
    if d.is_empty() {
        return None;
    }
    let mut v: u32 = 0;
    for &c in d {
        let x = (c as char).to_digit(radix)?;
        v = v.checked_mul(radix)?.checked_add(x)?;
    }
    Some(v)
}

/// XML 1.0 `Char`.
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

fn normalize_newlines(s: &str) -> Cow<'_, str> {
    if !s.contains('\r') {
        return Cow::Borrowed(s);
    }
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
    Cow::Owned(out)
}

/// Decode references (already validated by the reader) and normalise line ends; in
/// attribute values, literal whitespace characters become spaces.
pub fn unescape(raw: &str, attr: bool) -> Cow<'_, str> {
    let needs = raw.bytes().any(|b| b == b'&' || b == b'\r' || (attr && (b == b'\n' || b == b'\t')));
    if !needs {
        return Cow::Borrowed(raw);
    }
    let b = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        match b[i] {
            b'&' => {
                out.push_str(&raw[last..i]);
                let semi = match b[i..].iter().position(|&c| c == b';') {
                    Some(p) => i + p,
                    None => {
                        out.push_str(&raw[i..]);
                        return Cow::Owned(out);
                    }
                };
                let name = &raw[i + 1..semi];
                let c = match name {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "apos" => Some('\''),
                    "quot" => Some('"'),
                    _ => name.strip_prefix('#').and_then(|n| {
                        let v = match n.strip_prefix('x') {
                            Some(h) => parse_num(h.as_bytes(), 16),
                            None => parse_num(n.as_bytes(), 10),
                        };
                        v.and_then(char::from_u32)
                    }),
                };
                match c {
                    Some(c) => out.push(c),
                    None => out.push_str(&raw[i..=semi]),
                }
                i = semi + 1;
                last = i;
            }
            b'\r' => {
                out.push_str(&raw[last..i]);
                out.push(if attr { ' ' } else { '\n' });
                i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                last = i;
            }
            b'\n' | b'\t' if attr => {
                out.push_str(&raw[last..i]);
                out.push(' ');
                i += 1;
                last = i;
            }
            _ => i += 1,
        }
    }
    out.push_str(&raw[last..]);
    Cow::Owned(out)
}

/// Escape for element content.
pub fn escape_text(s: &str) -> Cow<'_, str> {
    escape(s, false)
}

/// Escape for a double-quoted attribute value.
pub fn escape_attr(s: &str) -> Cow<'_, str> {
    escape(s, true)
}

fn escape(s: &str, attr: bool) -> Cow<'_, str> {
    let bad =
        |c: char| matches!(c, '&' | '<' | '>' | '\r') || (attr && matches!(c, '"' | '\n' | '\t')) || !is_xml_char(c);
    if !s.chars().any(bad) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' if attr => out.push_str("&#10;"),
            '\t' if attr => out.push_str("&#9;"),
            c if !is_xml_char(c) => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// An owned element tree, for parts read as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub prefix: String,
    pub local: String,
    pub ns: String,
    pub attrs: Vec<Attribute>,
    pub children: Vec<Node>,
    /// Byte span of the start tag.
    pub start: usize,
    pub tag_end: usize,
    /// Byte offset where the end tag starts (`tag_end` for a self-closing tag): the
    /// content is `tag_end..close_start`.
    pub close_start: usize,
    /// Byte offset just past the end tag (or the self-closing tag).
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub prefix: String,
    pub local: String,
    pub ns: String,
    pub value: String,
    pub value_start: usize,
    pub value_end: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    /// Decoded text and the byte span of the construct.
    Text {
        text: String,
        start: usize,
        end: usize,
        cdata: bool,
    },
}

impl Element {
    pub fn is(&self, ns: &str, local: &str) -> bool {
        self.local == local && self.ns == ns
    }
    pub fn attr(&self, local: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.prefix.is_empty() && a.local == local).map(|a| a.value.as_str())
    }
    pub fn attr_ns(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.local == local && a.ns == ns).map(|a| a.value.as_str())
    }
    pub fn find_attr(&self, local: &str) -> Option<&Attribute> {
        self.attrs.iter().find(|a| a.prefix.is_empty() && a.local == local)
    }
    /// Child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text { .. } => None,
        })
    }
    /// Child elements named `local` in any namespace.
    pub fn children_named<'s>(&'s self, local: &'s str) -> impl Iterator<Item = &'s Element> + 's {
        self.elements().filter(move |e| e.local == local)
    }
    pub fn child(&self, local: &str) -> Option<&Element> {
        self.elements().find(|e| e.local == local)
    }
    /// Descendant elements (pre-order, self excluded).
    pub fn descendants(&self) -> Descendants<'_> {
        Descendants { stack: alloc::vec![self.children.iter()] }
    }
    /// All decoded text below this element, in document order.
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }
    fn collect_text(&self, out: &mut String) {
        for n in &self.children {
            match n {
                Node::Text { text, .. } => out.push_str(text),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }
    /// The qualified name to write for a sibling element `local` in this element's
    /// namespace prefix (`x:t` when this element is `x:si`).
    pub fn qualified(&self, local: &str) -> String {
        if self.prefix.is_empty() { String::from(local) } else { alloc::format!("{}:{}", self.prefix, local) }
    }
    /// Span of the single text node of this element, if it has exactly one.
    pub fn text_span(&self) -> Option<(usize, usize)> {
        let mut it = self.children.iter();
        match (it.next(), it.next()) {
            (Some(Node::Text { start, end, .. }), None) => Some((*start, *end)),
            _ => None,
        }
    }
    /// Text of direct text children only.
    pub fn own_text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            if let Node::Text { text, .. } = n {
                s.push_str(text);
            }
        }
        s
    }
}

pub struct Descendants<'e> {
    stack: Vec<core::slice::Iter<'e, Node>>,
}

impl<'e> Iterator for Descendants<'e> {
    type Item = &'e Element;
    fn next(&mut self) -> Option<&'e Element> {
        loop {
            let top = self.stack.last_mut()?;
            match top.next() {
                None => {
                    self.stack.pop();
                }
                Some(Node::Element(e)) => {
                    self.stack.push(e.children.iter());
                    return Some(e);
                }
                Some(Node::Text { .. }) => {}
            }
        }
    }
}

/// Parse a whole document into a tree (whitespace-only text kept).
pub fn parse(src: &str) -> Result<Element, Error> {
    parse_with(src, Limits::default())
}

pub fn parse_with(src: &str, limits: Limits) -> Result<Element, Error> {
    let mut r = Reader::with_limits(src, limits);
    let mut stack: Vec<Element> = Vec::new();
    let mut nodes = 0usize;
    let mut root = None;
    while let Some(ev) = r.next()? {
        match ev {
            Event::Start(t) => {
                nodes += 1 + t.attrs.len();
                if nodes > limits.max_nodes {
                    return err(t.start, ErrorKind::Limit);
                }
                stack.push(Element {
                    prefix: t.prefix.into(),
                    local: t.local.into(),
                    ns: t.ns.into_owned(),
                    attrs: t
                        .attrs
                        .iter()
                        .map(|a| Attribute {
                            prefix: a.prefix.into(),
                            local: a.local.into(),
                            ns: a.ns.clone().into_owned(),
                            value: a.value().into_owned(),
                            value_start: a.value_start,
                            value_end: a.value_end,
                            start: a.start,
                            end: a.end,
                        })
                        .collect(),
                    children: Vec::new(),
                    start: t.start,
                    tag_end: t.end,
                    close_start: t.end,
                    end: t.end,
                });
            }
            Event::End(e) => {
                let Some(mut el) = stack.pop() else { return err(e.start, ErrorKind::Structure) };
                el.close_start = e.start;
                el.end = e.end;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Element(el)),
                    None => root = Some(el),
                }
            }
            Event::Text(t) => {
                nodes += 1;
                if nodes > limits.max_nodes {
                    return err(t.start, ErrorKind::Limit);
                }
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Node::Text {
                        text: t.decode().into_owned(),
                        start: t.start,
                        end: t.end,
                        cdata: t.cdata,
                    });
                }
            }
            _ => {}
        }
    }
    root.ok_or(Error { pos: 0, kind: ErrorKind::Structure })
}

/// Byte-span edits on one source text, applied together.
#[derive(Clone, Debug, Default)]
pub struct Edits {
    list: Vec<(usize, usize, String)>,
}

impl Edits {
    pub fn new() -> Self {
        Edits { list: Vec::new() }
    }
    /// Replace `src[start..end]` with `with`.
    pub fn replace(&mut self, start: usize, end: usize, with: impl Into<String>) {
        self.list.push((start, end, with.into()));
    }
    pub fn delete(&mut self, start: usize, end: usize) {
        self.list.push((start, end, String::new()));
    }
    pub fn insert(&mut self, at: usize, with: impl Into<String>) {
        self.list.push((at, at, with.into()));
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    /// Apply to `src`. Overlapping edits: an edit inside an earlier, wider deletion
    /// or replacement is dropped (the wider one wins). Insertions at the same offset
    /// keep their order.
    pub fn apply(mut self, src: &str) -> String {
        // Stable sort by start, wider spans first among equal starts.
        // Insertions before replacements at the same offset, wider replacements first.
        self.list.sort_by(|a, b| a.0.cmp(&b.0).then((a.1 > a.0).cmp(&(b.1 > b.0))).then(b.1.cmp(&a.1)));
        let mut out = String::with_capacity(src.len());
        let mut at = 0;
        for (s, e, w) in self.list {
            if s < at || e > src.len() || s > e {
                continue;
            }
            if !src.is_char_boundary(s) || !src.is_char_boundary(e) {
                continue;
            }
            out.push_str(&src[at..s]);
            out.push_str(&w);
            at = e;
        }
        out.push_str(&src[at..]);
        out
    }
}
