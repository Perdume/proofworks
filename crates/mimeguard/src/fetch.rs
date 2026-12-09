//! Fetch Standard: how a browser turns one or more `Content-Type` header
//! values into the MIME type of a response.
//! <https://fetch.spec.whatwg.org/#concept-header-extract-mime-type>
//!
//! Two behaviours here differ from what most backends do:
//! - several `Content-Type` headers are combined with `", "`, and the value is
//!   split on commas outside quoted strings, so `text/plain, text/html` is
//!   rendered as `text/html`;
//! - a `charset` from an earlier value of the same essence carries over.

use crate::encoding::{self, Encoding};
use crate::whatwg::{self, MimeType, Units};
use alloc::string::String;
use alloc::vec::Vec;

/// Combine several header values the way a header list does when getting
/// a header: joined with `0x2C 0x20` (", ").
pub fn combine(values: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(b", ");
        }
        out.extend_from_slice(v);
    }
    out
}

/// "Get, decode, and split" a header value: isomorphic decode, then split on
/// U+002C outside HTTP quoted strings, trimming HTTP tab or space.
/// Returns byte strings (each byte one code point).
pub fn split(value: &[u8]) -> Vec<Vec<u8>> {
    let s = value;
    let mut pos = 0;
    let mut values = Vec::new();
    let mut temp: Vec<u8> = Vec::new();
    loop {
        let start = pos;
        while pos < s.len() && s[pos] != b'"' && s[pos] != b',' {
            pos += 1;
        }
        temp.extend_from_slice(&s[start..pos]);
        if pos < s.len() && s[pos] == b'"' {
            let start = pos;
            whatwg::skip_quoted(s, &mut pos);
            temp.extend_from_slice(&s[start..pos]);
            if pos < s.len() {
                continue;
            }
        }
        let mut a = 0;
        let mut b = temp.len();
        while a < b && matches!(temp[a], b'\t' | b' ') {
            a += 1;
        }
        while b > a && matches!(temp[b - 1], b'\t' | b' ') {
            b -= 1;
        }
        values.push(temp[a..b].to_vec());
        temp.clear();
        if pos >= s.len() {
            return values;
        }
        debug_assert_eq!(s[pos], b',');
        pos += 1;
    }
}

/// "Extract a MIME type" from the `Content-Type` header values of a header
/// list, in order. `None` is failure (no header, or no value parsed).
pub fn extract_mime_type(values: &[&[u8]]) -> Option<MimeType> {
    if values.is_empty() {
        return None;
    }
    let combined = combine(values);
    extract_from_combined(&combined)
}

/// [`extract_mime_type`] for a single, already combined header value.
pub fn extract_from_combined(value: &[u8]) -> Option<MimeType> {
    let mut charset: Option<String> = None;
    let mut essence: Option<String> = None;
    let mut mime: Option<MimeType> = None;
    for v in split(value) {
        let Some(mut t) = whatwg::parse_units(&v, Units::Latin1) else { continue };
        if t.is("*/*") {
            continue;
        }
        let e = t.essence();
        if essence.as_deref() != Some(e.as_str()) {
            charset = t.charset().map(String::from);
            essence = Some(e);
        } else if t.charset().is_none() {
            if let Some(c) = &charset {
                // Cannot fail: the value came out of a parsed MIME type.
                let _ = t.set_param("charset", c);
            }
        }
        mime = Some(t);
    }
    mime
}

/// "Legacy extract an encoding": the encoding a browser decodes a response
/// body with when the MIME type names one; `None` means the caller's
/// fallback encoding (no charset, or an unknown label).
pub fn legacy_extract_encoding(mime: Option<&MimeType>) -> Option<Encoding> {
    encoding::from_label(mime?.charset()?)
}
