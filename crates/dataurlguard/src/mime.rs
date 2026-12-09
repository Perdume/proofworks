//! MIME types as the WHATWG MIME Sniffing Standard parses and serializes them.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A MIME type record: lower-cased type and subtype, and parameters in order
/// of first appearance (names lower-cased, values as written).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MimeType {
    pub type_: String,
    pub subtype: String,
    pub parameters: Vec<(String, String)>,
}

/// HTTP whitespace: LF, CR, TAB, SPACE (not FF).
const fn is_http_ws(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\t' | ' ')
}

/// HTTP token code points.
pub const fn is_token(c: char) -> bool {
    matches!(c,
        '!' | '#' | '$' | '%' | '&' | '\'' | '*' | '+' | '-' | '.' | '^' | '_' | '`' | '|' | '~'
        | '0'..='9' | 'A'..='Z' | 'a'..='z')
}

/// HTTP quoted-string token code points.
const fn is_quoted_token(c: char) -> bool {
    matches!(c, '\t' | ' '..='~' | '\u{80}'..='\u{FF}')
}

impl MimeType {
    /// The "parse a MIME type" algorithm. `None` is failure.
    pub fn parse(input: &str) -> Option<MimeType> {
        Self::parse_impl(input, false)
    }

    /// With `raw_name_dedup`, a parameter counts as a duplicate only if its
    /// name *as written* equals an earlier (lower-cased) name: the behaviour
    /// of the `data-url` crate, modelled in [`crate::models`].
    pub(crate) fn parse_impl(input: &str, raw_name_dedup: bool) -> Option<MimeType> {
        let s: Vec<char> = input.trim_matches(is_http_ws).chars().collect();
        let mut p = 0;
        let start = p;
        while p < s.len() && s[p] != '/' {
            p += 1;
        }
        let type_: String = s[start..p].iter().collect();
        if type_.is_empty() || !type_.chars().all(is_token) {
            return None;
        }
        if p >= s.len() {
            return None;
        }
        p += 1;
        let start = p;
        while p < s.len() && s[p] != ';' {
            p += 1;
        }
        let subtype: String = s[start..p].iter().collect::<String>().trim_end_matches(is_http_ws).into();
        if subtype.is_empty() || !subtype.chars().all(is_token) {
            return None;
        }
        let mut mime = MimeType { type_: type_.to_ascii_lowercase(), subtype: subtype.to_ascii_lowercase(), parameters: Vec::new() };
        while p < s.len() {
            p += 1; // skip ';'
            while p < s.len() && is_http_ws(s[p]) {
                p += 1;
            }
            let start = p;
            while p < s.len() && s[p] != ';' && s[p] != '=' {
                p += 1;
            }
            let raw_name: String = s[start..p].iter().collect();
            let name = raw_name.to_ascii_lowercase();
            let dup_key = if raw_name_dedup { &raw_name } else { &name };
            if p >= s.len() {
                break;
            }
            if s[p] == ';' {
                continue;
            }
            p += 1; // skip '='
            if p >= s.len() {
                break;
            }
            let value: String;
            if s[p] == '"' {
                value = collect_quoted(&s, &mut p);
                while p < s.len() && s[p] != ';' {
                    p += 1;
                }
            } else {
                let start = p;
                while p < s.len() && s[p] != ';' {
                    p += 1;
                }
                let v: String = s[start..p].iter().collect();
                value = v.trim_end_matches(is_http_ws).into();
                if value.is_empty() {
                    continue;
                }
            }
            if !name.is_empty() && name.chars().all(is_token) && value.chars().all(is_quoted_token) && !mime.parameters.iter().any(|(n, _)| n == dup_key) {
                mime.parameters.push((name, value));
            }
        }
        Some(mime)
    }

    /// `type/subtype`.
    pub fn essence(&self) -> String {
        let mut s = String::with_capacity(self.type_.len() + 1 + self.subtype.len());
        s.push_str(&self.type_);
        s.push('/');
        s.push_str(&self.subtype);
        s
    }

    /// Value of the parameter `name` (lower-case).
    pub fn parameter(&self, name: &str) -> Option<&str> {
        self.parameters.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// The `charset` parameter, if any.
    pub fn charset(&self) -> Option<&str> {
        self.parameter("charset")
    }

    /// `text/plain;charset=US-ASCII`, the data: URL fallback type.
    pub fn text_plain_us_ascii() -> MimeType {
        MimeType { type_: "text".into(), subtype: "plain".into(), parameters: alloc::vec![("charset".into(), "US-ASCII".into())] }
    }
}

/// "Collect an HTTP quoted string" with extract-value set.
fn collect_quoted(s: &[char], p: &mut usize) -> String {
    let mut value = String::new();
    *p += 1; // the opening '"'
    loop {
        while *p < s.len() && s[*p] != '"' && s[*p] != '\\' {
            value.push(s[*p]);
            *p += 1;
        }
        if *p >= s.len() {
            break;
        }
        let q = s[*p];
        *p += 1;
        if q == '\\' {
            if *p >= s.len() {
                value.push('\\');
                break;
            }
            value.push(s[*p]);
            *p += 1;
        } else {
            break;
        }
    }
    value
}

/// The "serialize a MIME type" algorithm.
impl fmt::Display for MimeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.type_)?;
        f.write_str("/")?;
        f.write_str(&self.subtype)?;
        for (name, value) in &self.parameters {
            f.write_str(";")?;
            f.write_str(name)?;
            f.write_str("=")?;
            if !value.is_empty() && value.chars().all(is_token) {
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
