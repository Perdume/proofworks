//! XML text escaping with the SpreadsheetML `ST_Xstring` rules, and a small tokenizer for
//! reading packages back.
//!
//! `ST_Xstring` (ECMA-376 Part 1, 22.9.2.19) writes a character XML 1.0 cannot hold as
//! `_xHHHH_`, and a literal `_xHHHH_` in the text as `_x005F_xHHHH_` so that it is not
//! decoded. Excel and LibreOffice decode these; openpyxl 3.1 does not (see FINDINGS.md).
//! A carriage return is written as the character reference `&#13;`, which every XML parser
//! keeps (a raw CR would be normalized to LF), so even readers that skip `_xHHHH_` see it.

use alloc::string::String;
use alloc::vec::Vec;

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// Whether `s` starts with `_xHHHH_` (hex digits in either case).
pub fn starts_with_escape(s: &[u8]) -> bool {
    s.len() >= 7 && s[0] == b'_' && s[1] == b'x' && s[2..6].iter().all(|&b| is_hex(b)) && s[6] == b'_'
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn push_escape(out: &mut String, u: u32) {
    out.push_str("_x");
    for shift in [12, 8, 4, 0] {
        out.push(HEX[((u >> shift) & 0xF) as usize] as char);
    }
    out.push('_');
}

/// Whether `escape_text` changes anything beyond `&`, `<`, `>` (that is, whether a reader
/// that ignores `_xHHHH_` would see something else).
pub fn needs_xstring_escape(s: &str) -> bool {
    let b = s.as_bytes();
    s.chars().any(|c| ((c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r') || c == '\u{FFFE}' || c == '\u{FFFF}')
        || (0..b.len()).any(|i| starts_with_escape(&b[i..]))
}

/// Appends `s` as XML element text with `ST_Xstring` escaping.
pub fn escape_text(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let rep: Option<&str> = match c {
            '&' => Some("&amp;"),
            '<' => Some("&lt;"),
            '>' => Some("&gt;"),
            '\r' => Some("&#13;"),
            '\t' | '\n' => None,
            '_' if starts_with_escape(&bytes[i..]) => Some("_x005F_"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {
                out.push_str(&s[start..i]);
                push_escape(out, c as u32);
                start = i + c.len_utf8();
                continue;
            }
            _ => None,
        };
        if let Some(r) = rep {
            out.push_str(&s[start..i]);
            out.push_str(r);
            start = i + c.len_utf8();
        }
    }
    out.push_str(&s[start..]);
}

/// Appends `s` as an XML attribute value (inside double quotes). Characters XML cannot hold
/// become U+FFFD; attribute values here are sheet names, which cannot contain them anyway.
pub fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
}

/// Decodes `_xHHHH_` escapes (after XML entity decoding). Surrogate pairs written as two
/// escapes are combined; a lone surrogate becomes U+FFFD.
pub fn unescape_xstring(s: &str) -> String {
    let b = s.as_bytes();
    if !(0..b.len()).any(|i| starts_with_escape(&b[i..])) {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut start = 0;
    let hex = |at: usize| u32::from_str_radix(&s[at + 2..at + 6], 16).unwrap_or(0xFFFD);
    while i < b.len() {
        if starts_with_escape(&b[i..]) {
            out.push_str(&s[start..i]);
            let u = hex(i);
            i += 7;
            if (0xD800..0xDC00).contains(&u) && starts_with_escape(&b[i..]) {
                let v = hex(i);
                if (0xDC00..0xE000).contains(&v) {
                    i += 7;
                    out.push(char::from_u32(0x10000 + ((u - 0xD800) << 10) + (v - 0xDC00)).unwrap_or('\u{FFFD}'));
                    start = i;
                    continue;
                }
            }
            out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
            start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[start..]);
    out
}

/// One XML token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    /// `<name attr="v" ...>` or `<name .../>` (then `empty` is true). Names keep no prefix.
    Start {
        /// Local name.
        name: &'a str,
        /// Attributes: local name and decoded value.
        attrs: Vec<(&'a str, String)>,
        /// Self-closing.
        empty: bool,
    },
    /// `</name>`.
    End(&'a str),
    /// Character data, entities decoded (CDATA sections too).
    Text(String),
}

/// Why tokenizing failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset.
    pub offset: usize,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Decodes the five predefined entities and numeric character references; `None` on an
/// unknown or malformed reference.
pub fn decode_entities(s: &str) -> Option<String> {
    if !s.contains('&') {
        return Some(String::from(s));
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find(';')?;
        let ent = &tail[..end];
        let c = match ent {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&ent[2..], 16).ok()?)?
            }
            _ if ent.starts_with('#') => char::from_u32(ent[1..].parse().ok()?)?,
            _ => return None,
        };
        out.push(c);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Splits an XML document into tokens. Declarations, comments, processing instructions and
/// doctype are skipped. Enough XML 1.0 for SpreadsheetML parts; not a validating parser.
pub fn tokenize(src: &str) -> Result<Vec<Token<'_>>, XmlError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let err = |offset| XmlError { offset };
    while i < b.len() {
        if b[i] != b'<' {
            let end = src[i..].find('<').map_or(b.len(), |j| i + j);
            let text = decode_entities(&src[i..end]).ok_or(err(i))?;
            out.push(Token::Text(text));
            i = end;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with("<?") {
            i += rest.find("?>").ok_or(err(i))? + 2;
        } else if rest.starts_with("<!--") {
            i += rest.find("-->").ok_or(err(i))? + 3;
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").ok_or(err(i))?;
            out.push(Token::Text(String::from(&rest[9..end])));
            i += end + 3;
        } else if rest.starts_with("<!") {
            i += rest.find('>').ok_or(err(i))? + 1;
        } else if rest.starts_with("</") {
            let end = rest.find('>').ok_or(err(i))?;
            out.push(Token::End(local(rest[2..end].trim())));
            i += end + 1;
        } else {
            // start tag: find the closing '>' outside quotes
            let mut j = 1;
            let mut quote = 0u8;
            while j < rest.len() {
                let c = rest.as_bytes()[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            if j >= rest.len() {
                return Err(err(i));
            }
            let mut inner = &rest[1..j];
            let empty = inner.ends_with('/');
            if empty {
                inner = &inner[..inner.len() - 1];
            }
            let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
            let name = local(&inner[..name_end]);
            let mut attrs = Vec::new();
            let mut a = inner[name_end..].trim_start();
            while !a.is_empty() {
                let eq = a.find('=').ok_or(err(i))?;
                let key = local(a[..eq].trim());
                let v = a[eq + 1..].trim_start();
                let q = v.chars().next().ok_or(err(i))?;
                if q != '"' && q != '\'' {
                    return Err(err(i));
                }
                let close = v[1..].find(q).ok_or(err(i))? + 1;
                attrs.push((key, decode_entities(&v[1..close]).ok_or(err(i))?));
                a = v[close + 1..].trim_start();
            }
            out.push(Token::Start { name, attrs, empty });
            i += j + 1;
        }
    }
    Ok(out)
}
