//! Content-Type confusion: values that a browser and a backend parser read
//! differently, a strict subset on which they provably agree, and a repair
//! that rewrites the browser's reading into that subset.
//!
//! - [`analyze`] / [`analyze_headers`]: what the browser (Fetch "extract a
//!   MIME type"), Go `mime.ParseMediaType` and Python `email.message` each
//!   see, and every disagreement in acceptance, essence and charset.
//! - [`strict`]: accept only values in a small grammar (below) on which all
//!   three agree on essence and every parameter; return the canonical form.
//! - [`repair`]: the browser's MIME type, re-serialized inside that grammar.
//!
//! The strict grammar (bytes; `tchar` is the HTTP token set):
//!
//! ```text
//! value  = OWS type "/" subtype *( OWS ";" OWS param ) OWS
//! OWS    = *( SP / HTAB )
//! type   = 1*tchar          subtype = 1*tchar      ; essence is not */*
//! param  = name "=" ( 1*tchar / DQUOTE *qdtext DQUOTE )
//! name   = 1*( tchar except "*" )                   ; no RFC 2231 names
//! qdtext = HTAB / SP / %x21 / %x23-3A / %x3C-5B / %x5D-7E
//!                                                   ; no " \ ; and no bytes >= 0x80
//! ```
//!
//! and no parameter name twice (ASCII case-insensitive).

use crate::encoding::{self, Encoding};
use crate::fetch;
use crate::go::{self, GoMediaType};
use crate::python::{self, PyOutcome};
use crate::whatwg::{self, MimeType};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Who reads the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Parser {
    /// A browser: Fetch "extract a MIME type" over WHATWG "parse a MIME type".
    Browser,
    /// Go `mime.ParseMediaType` (on the first `Content-Type` header, as `Header.Get` returns).
    Go,
    /// Python `email.message.Message` (on the first `Content-Type` header, as `Message.get` returns).
    Python,
}

impl Parser {
    /// Short name.
    pub fn name(self) -> &'static str {
        match self {
            Parser::Browser => "browser",
            Parser::Go => "go",
            Parser::Python => "python",
        }
    }
}

/// One disagreement between the browser and a backend parser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// The backend takes the value as a media type (Python: falls back to
    /// `text/plain`); the browser has no MIME type and sniffs the body.
    AcceptsWhatBrowserRejects,
    /// The backend rejects a value the browser renders with a type.
    RejectsWhatBrowserAccepts,
    /// Both have a media type; the essences differ.
    EssenceDiffers,
    /// The browser decodes with a charset the backend does not see.
    CharsetHidden,
    /// The backend sees a charset the browser does not use.
    CharsetPhantom,
    /// Both see a charset; the values differ (ASCII case-insensitively).
    CharsetDiffers,
    /// The browser splits the value into a comma-separated list (or several
    /// headers were sent) and keeps the last valid entry; backends do not.
    BrowserList,
    /// The backend raises instead of answering (Python `get_content_charset()`
    /// raises `ValueError` for a NUL in an RFC 2231 charset name).
    Raises,
    /// Python decodes an RFC 2231 charset with a codec outside the model.
    Unmodeled,
}

impl Kind {
    /// Short name, as the CLI prints it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::AcceptsWhatBrowserRejects => "accepts-what-browser-rejects",
            Kind::RejectsWhatBrowserAccepts => "rejects-what-browser-accepts",
            Kind::EssenceDiffers => "essence-differs",
            Kind::CharsetHidden => "charset-hidden",
            Kind::CharsetPhantom => "charset-phantom",
            Kind::CharsetDiffers => "charset-differs",
            Kind::BrowserList => "browser-list",
            Kind::Raises => "raises",
            Kind::Unmodeled => "unmodeled",
        }
    }
}

/// A disagreement: which parser, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Finding {
    /// The parser that disagrees with the browser (`Browser` for [`Kind::BrowserList`]).
    pub parser: Parser,
    /// What differs.
    pub kind: Kind,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.parser.name(), self.kind.name())
    }
}

/// What each parser makes of a `Content-Type`, and where they disagree.
#[derive(Clone, Debug)]
pub struct Report {
    /// The browser's MIME type (`None`: failure, the body is sniffed).
    pub browser: Option<MimeType>,
    /// The decoder the browser picks from `charset` (`None`: its default).
    pub browser_encoding: Option<Encoding>,
    /// Go's three return values.
    pub go: GoMediaType,
    /// Python's content type and charset.
    pub python: PyOutcome,
    /// Every disagreement, sorted.
    pub findings: Vec<Finding>,
}

impl Report {
    /// No disagreement.
    pub fn is_consistent(&self) -> bool {
        self.findings.is_empty()
    }

    /// Whether `parser` disagrees with the browser in any way.
    pub fn flags(&self, parser: Parser) -> bool {
        self.findings.iter().any(|f| f.parser == parser)
    }
}

fn charset_cmp(browser: Option<&[u8]>, backend: Option<&[u8]>) -> Option<Kind> {
    match (browser, backend) {
        (None, None) => None,
        (Some(_), None) => Some(Kind::CharsetHidden),
        (None, Some(_)) => Some(Kind::CharsetPhantom),
        (Some(a), Some(b)) => (!a.eq_ignore_ascii_case(b)).then_some(Kind::CharsetDiffers),
    }
}

/// Analyze one `Content-Type` header value (raw bytes from the wire).
pub fn analyze(value: &[u8]) -> Report {
    analyze_headers(&[value])
}

/// Analyze the values of every `Content-Type` header of one message, in
/// order. The browser combines them; Go and Python read the first.
pub fn analyze_headers(values: &[&[u8]]) -> Report {
    let combined = fetch::combine(values);
    let browser = fetch::extract_from_combined(&combined);
    let first: &[u8] = values.first().copied().unwrap_or(b"");
    let go = go::parse_media_type(first);
    let python = python::content_type(first);
    let mut findings = Vec::new();
    let mut add = |parser, kind| findings.push(Finding { parser, kind });

    if values.len() > 1 || fetch::split(&combined).len() > 1 {
        add(Parser::Browser, Kind::BrowserList);
    }
    let b_essence = browser.as_ref().map(|m| m.essence());
    let b_charset: Option<Vec<u8>> = browser.as_ref().and_then(|m| m.charset()).map(|c| c.chars().map(|ch| ch as u32 as u8).collect());

    // Go: err == nil is acceptance.
    match (&browser, go.ok()) {
        (None, true) => add(Parser::Go, Kind::AcceptsWhatBrowserRejects),
        (Some(_), false) => add(Parser::Go, Kind::RejectsWhatBrowserAccepts),
        (Some(_), true) => {
            if b_essence.as_deref().map(str::as_bytes) != Some(go.mediatype.as_slice()) {
                add(Parser::Go, Kind::EssenceDiffers);
            }
        }
        (None, false) => {}
    }
    let go_charset = if go.ok() { go.charset() } else { None };
    if let Some(k) = charset_cmp(b_charset.as_deref(), go_charset) {
        add(Parser::Go, k);
    }

    // Python never rejects.
    match &python {
        PyOutcome::Unmodeled => add(Parser::Python, Kind::Unmodeled),
        PyOutcome::RaisesValueError { .. } => add(Parser::Python, Kind::Raises),
        PyOutcome::Modeled { charset, .. } => {
            if let Some(k) = charset_cmp(b_charset.as_deref(), charset.as_deref()) {
                add(Parser::Python, k);
            }
        }
    }
    if let Some(content_type) = python.content_type() {
        match &b_essence {
            None => add(Parser::Python, Kind::AcceptsWhatBrowserRejects),
            Some(e) => {
                if e.as_bytes() != content_type {
                    add(Parser::Python, Kind::EssenceDiffers);
                }
            }
        }
    }
    findings.sort();
    findings.dedup();
    let browser_encoding = fetch::legacy_extract_encoding(browser.as_ref());
    Report { browser, browser_encoding, go, python, findings }
}

/// Why [`strict`] refused a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Nothing but white space.
    Empty,
    /// The type is empty or has a byte outside the HTTP token set.
    BadType,
    /// No `/` after the type.
    NoSlash,
    /// The subtype is empty or has a byte outside the HTTP token set.
    BadSubtype,
    /// `*/*`, which the browser skips when extracting a MIME type.
    Wildcard,
    /// Something other than `;` or white space after a type or value.
    ExpectedSemicolon,
    /// An empty parameter (`;;` or a trailing `;`).
    EmptyParameter,
    /// A parameter name with a byte outside the HTTP token set.
    BadName,
    /// A parameter name containing `*` (RFC 2231: Go and Python decode it, browsers do not).
    StarName,
    /// A parameter name not followed directly by `=` (white space before `=` hides it from browsers).
    ExpectedEquals,
    /// Nothing after `=`, or white space right after it.
    BadValueStart,
    /// An unquoted value byte outside the HTTP token set.
    BadToken,
    /// A quoted string with `\`, `;`, a control byte or a byte >= 0x80.
    BadQuoted,
    /// A quoted string without its closing quote.
    Unterminated,
    /// A parameter name seen before (case-insensitively).
    Duplicate,
}

impl Reason {
    /// Short name.
    pub fn name(self) -> &'static str {
        match self {
            Reason::Empty => "empty",
            Reason::BadType => "bad-type",
            Reason::NoSlash => "no-slash",
            Reason::BadSubtype => "bad-subtype",
            Reason::Wildcard => "wildcard",
            Reason::ExpectedSemicolon => "expected-semicolon",
            Reason::EmptyParameter => "empty-parameter",
            Reason::BadName => "bad-name",
            Reason::StarName => "star-name",
            Reason::ExpectedEquals => "expected-equals",
            Reason::BadValueStart => "bad-value-start",
            Reason::BadToken => "bad-token",
            Reason::BadQuoted => "bad-quoted",
            Reason::Unterminated => "unterminated",
            Reason::Duplicate => "duplicate",
        }
    }
}

/// [`strict`] refused the value: why, and the byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// Why.
    pub reason: Reason,
    /// Byte offset in the input where the problem starts.
    pub at: usize,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.reason.name(), self.at)
    }
}

/// A byte allowed inside a strict quoted string.
#[inline]
pub fn is_strict_qdtext(c: u8) -> bool {
    c == b'\t' || c == b' ' || c == 0x21 || ((0x23..=0x7E).contains(&c) && c != b'\\' && c != b';')
}

fn is_ows(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// Accept `value` only if it is in the strict grammar (module docs). The
/// result is the MIME type every modeled parser reads; its serialization
/// (`to_string`/`to_bytes`) is the canonical form, itself strict.
pub fn strict(value: &[u8]) -> Result<MimeType, Rejection> {
    let s = value;
    let rej = |reason, at| Err(Rejection { reason, at });
    let mut i = 0;
    while i < s.len() && is_ows(s[i]) {
        i += 1;
    }
    if i == s.len() {
        return rej(Reason::Empty, i);
    }
    let t0 = i;
    while i < s.len() && whatwg::is_token_byte(s[i]) {
        i += 1;
    }
    if i == t0 {
        return rej(Reason::BadType, i);
    }
    if i == s.len() || s[i] != b'/' {
        return if i < s.len() && s[i] != b';' && !is_ows(s[i]) { rej(Reason::BadType, i) } else { rej(Reason::NoSlash, i) };
    }
    let ty = &s[t0..i];
    i += 1;
    let s0 = i;
    while i < s.len() && whatwg::is_token_byte(s[i]) {
        i += 1;
    }
    if i == s0 {
        return rej(Reason::BadSubtype, i);
    }
    if ty == b"*" && &s[s0..i] == b"*" {
        return rej(Reason::Wildcard, t0);
    }
    let mut names: Vec<&[u8]> = Vec::new();
    loop {
        // After a type or a value: OWS, then ";" or the end.
        while i < s.len() && is_ows(s[i]) {
            i += 1;
        }
        if i == s.len() {
            break;
        }
        if s[i] != b';' {
            return rej(if whatwg::is_token_byte(s[i]) || s[i] == b'/' { Reason::BadSubtype } else { Reason::ExpectedSemicolon }, i);
        }
        i += 1;
        while i < s.len() && is_ows(s[i]) {
            i += 1;
        }
        let n0 = i;
        while i < s.len() && whatwg::is_token_byte(s[i]) {
            i += 1;
        }
        let name = &s[n0..i];
        if name.is_empty() {
            return rej(if i == s.len() || s[i] == b';' { Reason::EmptyParameter } else { Reason::BadName }, i);
        }
        if let Some(p) = name.iter().position(|&c| c == b'*') {
            return rej(Reason::StarName, n0 + p);
        }
        if i == s.len() || s[i] != b'=' {
            return rej(if i < s.len() && !is_ows(s[i]) && s[i] != b';' { Reason::BadName } else { Reason::ExpectedEquals }, i);
        }
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return rej(Reason::Duplicate, n0);
        }
        names.push(name);
        i += 1;
        if i == s.len() || is_ows(s[i]) || s[i] == b';' {
            return rej(Reason::BadValueStart, i);
        }
        if s[i] == b'"' {
            i += 1;
            while i < s.len() && is_strict_qdtext(s[i]) {
                i += 1;
            }
            if i == s.len() {
                return rej(Reason::Unterminated, i);
            }
            if s[i] != b'"' {
                return rej(Reason::BadQuoted, i);
            }
            i += 1;
        } else {
            let v0 = i;
            while i < s.len() && whatwg::is_token_byte(s[i]) {
                i += 1;
            }
            if i == v0 || (i < s.len() && !is_ows(s[i]) && s[i] != b';') {
                return rej(Reason::BadToken, i);
            }
        }
    }
    // Inside the grammar the WHATWG parse keeps every parameter.
    let m = whatwg::parse_bytes(value);
    debug_assert!(m.as_ref().is_some_and(|m| m.param_count() == names.len()));
    m.ok_or(Rejection { reason: Reason::BadType, at: 0 })
}

/// [`strict`], then the canonical serialization as bytes.
pub fn canonicalize(value: &[u8]) -> Result<Vec<u8>, Rejection> {
    strict(value).map(|m| m.to_bytes())
}

/// The result of [`repair`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repair {
    /// The browser's MIME type as a strict, canonical value.
    pub value: Vec<u8>,
    /// Parameters of the browser's MIME type that the strict grammar cannot
    /// carry (RFC 2231 names, values with `\`, `"`, `;`, controls or
    /// bytes >= 0x80), dropped from `value`.
    pub dropped: Vec<(String, String)>,
}

/// Rewrite `Content-Type` header values to what the browser would use,
/// inside the strict grammar, so every modeled parser reads the result the
/// same way. `None` when the browser has no MIME type (or only `*/*`):
/// then send a fixed type such as `application/octet-stream` with
/// `X-Content-Type-Options: nosniff` instead.
pub fn repair(values: &[&[u8]]) -> Option<Repair> {
    let m = fetch::extract_mime_type(values)?;
    let mut out = MimeType::new(m.type_(), m.subtype()).ok()?;
    let mut dropped = Vec::new();
    for (n, v) in m.params() {
        let ok = !n.contains('*') && v.bytes().all(|c| c != b'"' && is_strict_qdtext(c));
        if ok {
            out.set_param(n, v).ok()?;
        } else {
            dropped.push((String::from(n), String::from(v)));
        }
    }
    let value = out.to_bytes();
    debug_assert!(strict(&value).is_ok());
    Some(Repair { value, dropped })
}

/// The decoder a browser would use for a body with this `Content-Type`
/// value, if the value names one.
pub fn browser_encoding(value: &[u8]) -> Option<Encoding> {
    fetch::legacy_extract_encoding(fetch::extract_from_combined(value).as_ref())
}

/// Whether the charset label `label` names an encoding the browser has.
pub fn is_known_charset(label: &str) -> bool {
    encoding::from_label(label).is_some()
}
