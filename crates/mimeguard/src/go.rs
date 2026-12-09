//! A model of Go's `mime.ParseMediaType` (Go 1.24, `src/mime/mediatype.go`),
//! the parser behind `net/http` form handling, `multipart` and most Go
//! middleware that looks at `Content-Type`.
//!
//! Input is the header value as Go holds it: raw bytes in a `string`.
//! `tests/models.rs` checks this model against the real Go runtime's output
//! recorded in `tests/data/oracle-record.tsv` (`make verify-full` re-runs Go).
//!
//! Behaviour that differs from browsers (WHATWG):
//! - a value without a slash (`bogus`) is accepted: the parser also serves
//!   `Content-Disposition`;
//! - tokens follow RFC 2045, so `{` and `}` are token characters;
//! - Unicode white space (VT, FF, NEL, NBSP, U+2028, ...) is trimmed and
//!   skipped, and `U+0130`/`U+212A` lowercase to `i`/`k`;
//! - any malformed parameter fails the whole call (the browser skips it), and
//!   duplicate parameters with different values fail it too, so a `charset`
//!   the browser uses is never returned;
//! - RFC 2231 `charset*=utf-8''x` and `charset*0=...` continuations are
//!   decoded into `charset`, which the browser ignores.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// The error `mime.ParseMediaType` returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GoError {
    /// `mime: no media type`
    NoMediaType,
    /// `mime: expected slash after first token`
    ExpectedSlash,
    /// `mime: expected token after slash`
    ExpectedTokenAfterSlash,
    /// `mime: unexpected content after media subtype`
    UnexpectedContent,
    /// `mime.ErrInvalidMediaParameter` (the media type is still returned)
    InvalidMediaParameter,
    /// `mime: duplicate parameter name`
    DuplicateParameterName,
}

impl GoError {
    /// Short code used in the oracle record.
    pub fn code(self) -> &'static str {
        match self {
            GoError::NoMediaType => "notype",
            GoError::ExpectedSlash => "slash",
            GoError::ExpectedTokenAfterSlash => "subtype",
            GoError::UnexpectedContent => "trailing",
            GoError::InvalidMediaParameter => "param",
            GoError::DuplicateParameterName => "dup",
        }
    }

    /// Go's error message.
    pub fn message(self) -> &'static str {
        match self {
            GoError::NoMediaType => "mime: no media type",
            GoError::ExpectedSlash => "mime: expected slash after first token",
            GoError::ExpectedTokenAfterSlash => "mime: expected token after slash",
            GoError::UnexpectedContent => "mime: unexpected content after media subtype",
            GoError::InvalidMediaParameter => "mime: invalid media parameter",
            GoError::DuplicateParameterName => "mime: duplicate parameter name",
        }
    }
}

/// The three return values of `mime.ParseMediaType(v)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoMediaType {
    /// `mediatype`: lowercase, trimmed; empty on every error except
    /// [`GoError::InvalidMediaParameter`].
    pub mediatype: Vec<u8>,
    /// `params`: `None` is Go's nil map (every error).
    pub params: Option<BTreeMap<Vec<u8>, Vec<u8>>>,
    /// `err`.
    pub err: Option<GoError>,
}

impl GoMediaType {
    /// Accepted: `err == nil`.
    pub fn ok(&self) -> bool {
        self.err.is_none()
    }

    /// `params["charset"]` when `err == nil`.
    pub fn charset(&self) -> Option<&[u8]> {
        self.params.as_ref()?.get(&b"charset"[..]).map(|v| v.as_slice())
    }

    /// The media type a caller that ignores `err` (`ct, _, _ :=`, as
    /// `net/http` form parsing does) goes on with.
    pub fn lenient_mediatype(&self) -> &[u8] {
        &self.mediatype
    }
}

/// Go's `utf8.DecodeRune`: (rune, width); invalid input is (U+FFFD, 1).
fn decode_rune(s: &[u8]) -> (u32, usize) {
    let b0 = s[0];
    if b0 < 0x80 {
        return (b0 as u32, 1);
    }
    let (n, min, init) = match b0 {
        0xC2..=0xDF => (2, 0x80, (b0 & 0x1F) as u32),
        0xE0..=0xEF => (3, 0x800, (b0 & 0x0F) as u32),
        0xF0..=0xF4 => (4, 0x10000, (b0 & 0x07) as u32),
        _ => return (0xFFFD, 1),
    };
    if s.len() < n {
        return (0xFFFD, 1);
    }
    let mut r = init;
    for &c in &s[1..n] {
        if c & 0xC0 != 0x80 {
            return (0xFFFD, 1);
        }
        r = (r << 6) | (c & 0x3F) as u32;
    }
    if r < min || r > 0x10FFFF || (0xD800..=0xDFFF).contains(&r) {
        return (0xFFFD, 1);
    }
    (r, n)
}

/// `unicode.IsSpace`.
fn is_space(r: u32) -> bool {
    matches!(r, 0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000)
}

/// `strings.TrimLeftFunc(s, unicode.IsSpace)`.
fn trim_left_space(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() {
        let (r, n) = decode_rune(s);
        if !is_space(r) {
            break;
        }
        s = &s[n..];
    }
    s
}

/// `strings.TrimSpace(s)`.
fn trim_space(s: &[u8]) -> &[u8] {
    let s = trim_left_space(s);
    let mut end = 0;
    let mut i = 0;
    while i < s.len() {
        let (r, n) = decode_rune(&s[i..]);
        i += n;
        if !is_space(r) {
            end = i;
        }
    }
    &s[..end]
}

/// `strings.ToLower`, exact wherever the result can matter: ASCII, plus the
/// two non-ASCII runes whose lowercase is ASCII. Other runes keep their bytes
/// (their lowercase is non-ASCII, so never a token character either way, and
/// letter case does not change `unicode.IsSpace`).
fn to_lower(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let (r, n) = decode_rune(&s[i..]);
        match r {
            0x130 => out.push(b'i'),
            0x212A => out.push(b'k'),
            _ => out.extend(s[i..i + n].iter().map(|c| c.to_ascii_lowercase())),
        }
        i += n;
    }
    out
}

/// RFC 2045 tspecials.
fn is_tspecial(c: u8) -> bool {
    b"()<>@,;:\\\"/[]?=".contains(&c)
}

/// RFC 2045 token character: `0x20 < c < 0x7f` and not a tspecial.
fn is_token_char(c: u8) -> bool {
    c > 0x20 && c < 0x7f && !is_tspecial(c)
}

/// `consumeToken`. Multi-byte runes and invalid bytes are never token
/// characters, so a byte scan finds the same index as `strings.IndexFunc`.
fn consume_token(v: &[u8]) -> (&[u8], &[u8]) {
    let n = v.iter().position(|&c| !is_token_char(c)).unwrap_or(v.len());
    (&v[..n], &v[n..])
}

/// `consumeValue`: `None` is Go's `("", v)` failure.
fn consume_value(v: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    if v.is_empty() {
        return None;
    }
    if v[0] != b'"' {
        let (t, rest) = consume_token(v);
        return if t.is_empty() { None } else { Some((t.to_vec(), rest)) };
    }
    let mut buf = Vec::new();
    let mut i = 1;
    while i < v.len() {
        let r = v[i];
        if r == b'"' {
            return Some((buf, &v[i + 1..]));
        }
        // MSIE path quirk: a backslash only escapes a tspecial.
        if r == b'\\' && i + 1 < v.len() && is_tspecial(v[i + 1]) {
            buf.push(v[i + 1]);
            i += 2;
            continue;
        }
        if r == b'\r' || r == b'\n' {
            return None;
        }
        buf.push(r);
        i += 1;
    }
    None
}

/// `consumeMediaParam`: `None` is Go's `("", "", v)` failure.
fn consume_media_param(v: &[u8]) -> Option<(Vec<u8>, Vec<u8>, &[u8])> {
    let rest = trim_left_space(v);
    let rest = rest.strip_prefix(b";")?;
    let rest = trim_left_space(rest);
    let (param, rest) = consume_token(rest);
    if param.is_empty() {
        return None;
    }
    let param = param.to_ascii_lowercase();
    let rest = trim_left_space(rest);
    let rest = rest.strip_prefix(b"=")?;
    let rest = trim_left_space(rest);
    let (value, rest) = consume_value(rest)?;
    Some((param, value, rest))
}

/// `checkMediaTypeDisposition`.
fn check_media_type(s: &[u8]) -> Result<(), GoError> {
    let (typ, rest) = consume_token(s);
    if typ.is_empty() {
        return Err(GoError::NoMediaType);
    }
    if rest.is_empty() {
        return Ok(());
    }
    let Some(rest) = rest.strip_prefix(b"/") else { return Err(GoError::ExpectedSlash) };
    let (sub, rest) = consume_token(rest);
    if sub.is_empty() {
        return Err(GoError::ExpectedTokenAfterSlash);
    }
    if !rest.is_empty() {
        return Err(GoError::UnexpectedContent);
    }
    Ok(())
}

fn is_hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

fn unhex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    }
}

/// `percentHexUnescape`.
fn percent_hex_unescape(s: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'%' {
            i += 1;
            continue;
        }
        if i + 2 >= s.len() || !is_hex(s[i + 1]) || !is_hex(s[i + 2]) {
            return None;
        }
        i += 3;
    }
    let mut t = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            t.push(unhex(s[i + 1]) << 4 | unhex(s[i + 2]));
            i += 3;
        } else {
            t.push(s[i]);
            i += 1;
        }
    }
    Some(t)
}

/// `decode2231Enc`: only `us-ascii` and `utf-8` are decoded.
fn decode_2231_enc(v: &[u8]) -> Option<Vec<u8>> {
    // strings.SplitN(v, "'", 3)
    let a = v.iter().position(|&c| c == b'\'')?;
    let b = a + 1 + v[a + 1..].iter().position(|&c| c == b'\'')?;
    let charset = to_lower(&v[..a]);
    if charset.is_empty() || (charset != b"us-ascii" && charset != b"utf-8") {
        return None;
    }
    percent_hex_unescape(&v[b + 1..])
}

/// `mime.ParseMediaType(v)`.
pub fn parse_media_type(v: &[u8]) -> GoMediaType {
    let fail = |err| GoMediaType { mediatype: Vec::new(), params: None, err: Some(err) };
    let base_len = v.iter().position(|&c| c == b';').unwrap_or(v.len());
    let lowered = to_lower(&v[..base_len]);
    let mediatype = trim_space(&lowered).to_vec();
    if let Err(e) = check_media_type(&mediatype) {
        return fail(e);
    }
    let mut params: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
    let mut continuation: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, Vec<u8>>> = BTreeMap::new();
    let mut v = &v[base_len..];
    while !v.is_empty() {
        v = trim_left_space(v);
        if v.is_empty() {
            break;
        }
        let Some((key, value, rest)) = consume_media_param(v) else {
            if trim_space(v) == b";" {
                break; // trailing semicolons are not an error
            }
            return GoMediaType { mediatype, params: None, err: Some(GoError::InvalidMediaParameter) };
        };
        let pmap = match key.iter().position(|&c| c == b'*') {
            Some(star) => continuation.entry(key[..star].to_vec()).or_default(),
            None => &mut params,
        };
        if let Some(old) = pmap.get(&key) {
            if *old != value {
                return fail(GoError::DuplicateParameterName);
            }
        }
        pmap.insert(key, value);
        v = rest;
    }
    // Stitch RFC 2231 continuations ("foo*", "foo*0", "foo*0*", ...).
    for (key, pieces) in &continuation {
        let mut single = key.clone();
        single.push(b'*');
        if let Some(v) = pieces.get(&single) {
            if let Some(d) = decode_2231_enc(v) {
                params.insert(key.clone(), d);
            }
            continue;
        }
        let mut buf = Vec::new();
        let mut valid = false;
        let mut n: u64 = 0;
        loop {
            let mut simple = key.clone();
            simple.push(b'*');
            simple.extend_from_slice(u64_dec(n).as_bytes());
            if let Some(v) = pieces.get(&simple) {
                valid = true;
                buf.extend_from_slice(v);
                n += 1;
                continue;
            }
            simple.push(b'*');
            let Some(v) = pieces.get(&simple) else { break };
            valid = true;
            if n == 0 {
                if let Some(d) = decode_2231_enc(v) {
                    buf.extend_from_slice(&d);
                }
            } else {
                buf.extend_from_slice(&percent_hex_unescape(v).unwrap_or_default());
            }
            n += 1;
        }
        if valid {
            params.insert(key.clone(), buf);
        }
    }
    GoMediaType { mediatype, params: Some(params), err: None }
}

fn u64_dec(n: u64) -> String {
    alloc::format!("{n}")
}
