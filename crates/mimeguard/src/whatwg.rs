//! WHATWG MIME Sniffing §4: the MIME type record, "parse a MIME type",
//! "parse a MIME type from bytes" and "serialize a MIME type".
//!
//! This is the algorithm browsers run on a `Content-Type` value to decide the
//! type a response is rendered as and the charset it is decoded with.
//! <https://mimesniff.spec.whatwg.org/#parsing-a-mime-type>
//!
//! The parser runs over code units with ASCII delimiters, so one routine
//! serves both inputs:
//! - `&str` input: UTF-8 code units; every non-ASCII code point is a run of
//!   bytes >= 0x80 and is never a delimiter or a token code point;
//! - `&[u8]` input: each byte is one code point (isomorphic decode, the
//!   spec's "parse a MIME type from bytes").

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// HTTP whitespace: U+000A LF, U+000D CR, U+0009 TAB, U+0020 SPACE.
#[inline]
pub(crate) fn is_http_ws(c: u8) -> bool {
    matches!(c, b'\n' | b'\r' | b'\t' | b' ')
}

/// HTTP token code points: `!#$%&'*+-.^_` + "`|~" + ASCII alphanumerics.
#[inline]
pub fn is_token_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~')
}

/// `s` is non-empty and solely HTTP token code points.
#[inline]
pub fn is_token(s: &[u8]) -> bool {
    !s.is_empty() && s.iter().all(|&c| is_token_byte(c))
}

/// HTTP quoted-string token code point: TAB, U+0020..=U+007E, U+0080..=U+00FF.
#[inline]
fn is_quoted_token_cp(c: u32) -> bool {
    c == 0x09 || (0x20..=0x7E).contains(&c) || (0x80..=0xFF).contains(&c)
}

fn trim_http_ws(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_http_ws(s[a]) {
        a += 1;
    }
    while b > a && is_http_ws(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

fn trim_trailing_http_ws(s: &[u8]) -> &[u8] {
    let mut b = s.len();
    while b > 0 && is_http_ws(s[b - 1]) {
        b -= 1;
    }
    &s[..b]
}

/// How code units map to code points.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Units {
    /// One byte is one code point (isomorphic decode).
    Latin1,
    /// The bytes of a `&str`.
    Utf8,
}

impl Units {
    /// Length in code units of the code point starting at `s[i]`.
    #[inline]
    fn cp_len(self, s: &[u8], i: usize) -> usize {
        match self {
            Units::Latin1 => 1,
            Units::Utf8 => match s[i] {
                0x00..=0x7F => 1,
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                _ => 4,
            },
        }
    }

    /// Every code point of `s` is an HTTP quoted-string token code point.
    fn all_quoted_token(self, s: &[u8]) -> bool {
        match self {
            Units::Latin1 => s.iter().all(|&c| is_quoted_token_cp(c as u32)),
            // The value is a concatenation of whole code points of a &str.
            Units::Utf8 => match core::str::from_utf8(s) {
                Ok(t) => t.chars().all(|c| is_quoted_token_cp(c as u32)),
                Err(_) => false,
            },
        }
    }

    /// Code units of a value (all code points <= U+00FF) to a String.
    fn to_string(self, s: &[u8]) -> String {
        match self {
            Units::Latin1 => s.iter().map(|&c| c as char).collect(),
            Units::Utf8 => String::from_utf8(s.to_vec()).unwrap_or_default(),
        }
    }
}

/// A MIME type record: lowercase type and subtype, and an ordered map of
/// parameters (lowercase names; values made of HTTP quoted-string token code
/// points, so every value code point is at most U+00FF).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MimeType {
    ty: String,
    subtype: String,
    params: Vec<(String, String)>,
}

/// Error from the [`MimeType`] builder methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// Type, subtype or parameter name is empty or not solely HTTP token code points.
    NotToken,
    /// Parameter value has a code point outside the HTTP quoted-string token code points.
    BadValue,
}

impl MimeType {
    /// A MIME type with no parameters. Type and subtype must be HTTP tokens;
    /// they are stored in ASCII lowercase.
    pub fn new(ty: &str, subtype: &str) -> Result<Self, BuildError> {
        if !is_token(ty.as_bytes()) || !is_token(subtype.as_bytes()) {
            return Err(BuildError::NotToken);
        }
        Ok(MimeType { ty: ty.to_ascii_lowercase(), subtype: subtype.to_ascii_lowercase(), params: Vec::new() })
    }

    /// Set a parameter (name is lowercased). Replaces an existing value in
    /// place, otherwise appends, as the spec's ordered map does.
    pub fn set_param(&mut self, name: &str, value: &str) -> Result<(), BuildError> {
        if !is_token(name.as_bytes()) {
            return Err(BuildError::NotToken);
        }
        if !value.chars().all(|c| is_quoted_token_cp(c as u32)) {
            return Err(BuildError::BadValue);
        }
        let name = name.to_ascii_lowercase();
        match self.params.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = String::from(value),
            None => self.params.push((name, String::from(value))),
        }
        Ok(())
    }

    /// Remove a parameter; returns its value.
    pub fn remove_param(&mut self, name: &str) -> Option<String> {
        let i = self.params.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))?;
        Some(self.params.remove(i).1)
    }

    /// The type, in ASCII lowercase.
    pub fn type_(&self) -> &str {
        &self.ty
    }

    /// The subtype, in ASCII lowercase.
    pub fn subtype(&self) -> &str {
        &self.subtype
    }

    /// The essence: `type/subtype`.
    pub fn essence(&self) -> String {
        let mut s = String::with_capacity(self.ty.len() + 1 + self.subtype.len());
        s.push_str(&self.ty);
        s.push('/');
        s.push_str(&self.subtype);
        s
    }

    /// Whether the essence equals `essence` (ASCII case-insensitive).
    pub fn is(&self, essence: &str) -> bool {
        match essence.split_once('/') {
            Some((t, s)) => self.ty.eq_ignore_ascii_case(t) && self.subtype.eq_ignore_ascii_case(s),
            None => false,
        }
    }

    /// Parameters in order.
    pub fn params(&self) -> impl Iterator<Item = (&str, &str)> {
        self.params.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }

    /// Number of parameters.
    pub fn param_count(&self) -> usize {
        self.params.len()
    }

    /// The value of parameter `name` (matched ASCII case-insensitively).
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The `charset` parameter, exactly as the browser takes it.
    pub fn charset(&self) -> Option<&str> {
        self.param("charset")
    }

    /// "Serialize a MIME type to bytes": the serialization, isomorphic
    /// encoded (every code point is at most U+00FF by construction).
    pub fn to_bytes(&self) -> Vec<u8> {
        let s = alloc::format!("{self}");
        s.chars().map(|c| c as u32 as u8).collect()
    }
}

/// "Serialize a MIME type".
impl fmt::Display for MimeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.ty)?;
        f.write_str("/")?;
        f.write_str(&self.subtype)?;
        for (name, value) in &self.params {
            f.write_str(";")?;
            f.write_str(name)?;
            f.write_str("=")?;
            if is_token(value.as_bytes()) {
                f.write_str(value)?;
            } else {
                f.write_str("\"")?;
                for c in value.chars() {
                    if c == '"' || c == '\\' {
                        f.write_str("\\")?;
                    }
                    fmt::Write::write_char(f, c)?;
                }
                f.write_str("\"")?;
            }
        }
        Ok(())
    }
}

/// "Collect an HTTP quoted string" with extract-value true (Fetch §2.2).
/// `pos` points at the opening U+0022.
pub(crate) fn collect_quoted(s: &[u8], pos: &mut usize, units: Units) -> Vec<u8> {
    debug_assert_eq!(s[*pos], b'"');
    let mut value = Vec::new();
    *pos += 1;
    loop {
        let start = *pos;
        while *pos < s.len() && s[*pos] != b'"' && s[*pos] != b'\\' {
            *pos += 1;
        }
        value.extend_from_slice(&s[start..*pos]);
        if *pos >= s.len() {
            break;
        }
        let q = s[*pos];
        *pos += 1;
        if q == b'\\' {
            if *pos >= s.len() {
                value.push(b'\\');
                break;
            }
            let n = units.cp_len(s, *pos);
            value.extend_from_slice(&s[*pos..*pos + n]);
            *pos += n;
        } else {
            break;
        }
    }
    value
}

/// Collect an HTTP quoted string without extracting (returns the raw span,
/// both quotes included when present). Used by "get, decode, and split".
pub(crate) fn skip_quoted(s: &[u8], pos: &mut usize) {
    debug_assert_eq!(s[*pos], b'"');
    *pos += 1;
    loop {
        while *pos < s.len() && s[*pos] != b'"' && s[*pos] != b'\\' {
            *pos += 1;
        }
        if *pos >= s.len() {
            break;
        }
        let q = s[*pos];
        *pos += 1;
        if q == b'\\' {
            if *pos >= s.len() {
                break;
            }
            *pos += 1;
        } else {
            break;
        }
    }
}

pub(crate) fn parse_units(input: &[u8], units: Units) -> Option<MimeType> {
    // 1. Remove leading and trailing HTTP whitespace.
    let s = trim_http_ws(input);
    let mut pos = 0;
    // 3-4. type: code points up to "/".
    while pos < s.len() && s[pos] != b'/' {
        pos += 1;
    }
    let ty = &s[..pos];
    if !is_token(ty) {
        return None;
    }
    // 5-6.
    if pos >= s.len() {
        return None;
    }
    pos += 1;
    // 7-9. subtype: code points up to ";", trailing HTTP whitespace removed.
    let start = pos;
    while pos < s.len() && s[pos] != b';' {
        pos += 1;
    }
    let subtype = trim_trailing_http_ws(&s[start..pos]);
    if !is_token(subtype) {
        return None;
    }
    // 10.
    let mut mt = MimeType { ty: units.to_string(ty).to_ascii_lowercase(), subtype: units.to_string(subtype).to_ascii_lowercase(), params: Vec::new() };
    // 11.
    while pos < s.len() {
        // 11.1 skip ";"  11.2 skip HTTP whitespace.
        pos += 1;
        while pos < s.len() && is_http_ws(s[pos]) {
            pos += 1;
        }
        // 11.3 name: up to ";" or "=".
        let start = pos;
        while pos < s.len() && s[pos] != b';' && s[pos] != b'=' {
            pos += 1;
        }
        let name = &s[start..pos];
        // 11.5
        if pos < s.len() {
            if s[pos] == b';' {
                continue;
            }
            pos += 1;
        }
        // 11.6
        if pos >= s.len() {
            break;
        }
        // 11.7-11.9
        let value: Vec<u8> = if s[pos] == b'"' {
            let v = collect_quoted(s, &mut pos, units);
            while pos < s.len() && s[pos] != b';' {
                pos += 1;
            }
            v
        } else {
            let start = pos;
            while pos < s.len() && s[pos] != b';' {
                pos += 1;
            }
            let v = trim_trailing_http_ws(&s[start..pos]);
            if v.is_empty() {
                continue;
            }
            v.to_vec()
        };
        // 11.10
        if is_token(name) && units.all_quoted_token(&value) {
            let name = units.to_string(name).to_ascii_lowercase();
            if !mt.params.iter().any(|(n, _)| *n == name) {
                mt.params.push((name, units.to_string(&value)));
            }
        }
    }
    Some(mt)
}

/// "Parse a MIME type" on a string. `None` is the spec's failure.
pub fn parse(input: &str) -> Option<MimeType> {
    parse_units(input.as_bytes(), Units::Utf8)
}

/// "Parse a MIME type from bytes": isomorphic decode (byte = code point),
/// then parse. This is what a browser does with a `Content-Type` header value.
pub fn parse_bytes(input: &[u8]) -> Option<MimeType> {
    parse_units(input, Units::Latin1)
}
