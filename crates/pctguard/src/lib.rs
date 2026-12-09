//! `pctguard` — a zero-dependency **strict** percent-decoder (RFC 3986 `%XX`)
//! plus a detector for percent-encoded strings that Go, Python and Node decode
//! into *different* results. Percent-decoding sits right on the path-traversal /
//! double-encoding / WAF-bypass attack surface, and the three standard decoders
//! disagree sharply (research/round22):
//!
//! | input      | Python `unquote`   | Node `decodeURIComponent` | Go `QueryUnescape` |
//! |------------|--------------------|---------------------------|--------------------|
//! | `%2` / `%` | kept **literal**   | **throws**                | **error**          |
//! | `%ff`      | `U+FFFD` (replace) | **throws**                | raw byte `0xff`    |
//! | `%C0%80`   | `U+FFFD`×          | **throws**                | raw bytes `c0 80`  |
//! | `a+b`      | `a+b`              | `a+b`                     | `a b` (**+→space**)|
//!
//! Python is lenient (keeps malformed `%`, replaces bad UTF-8), Node is strict
//! (throws), Go keeps raw bytes and turns `+` into a space in query context. A
//! WAF that decodes one way and a backend that decodes another is how
//! double-encoded `%252e%252e` or overlong `%C0%AF` slips through.
//!
//! [`decode_strict`] returns the one unambiguous byte decoding (well-formed
//! `%XX` only, `+` kept literal); [`hazards`] flags why a string is risky.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// Why a strict percent-decode was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PctError {
    /// A `%` not followed by exactly two hex digits.
    MalformedPercent,
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes to raw bytes (RFC 3986). `+` is kept literal (this is
/// not form decoding). Rejects any malformed `%`. UTF-8 validity is *not*
/// enforced — the result is bytes; see [`hazards`] for the divergence that
/// invalid UTF-8 causes across decoders.
pub fn decode_strict(s: &[u8]) -> Result<Vec<u8>, PctError> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            if i + 2 < s.len() {
                if let (Some(h), Some(l)) = (hex_val(s[i + 1]), hex_val(s[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                    continue;
                }
            }
            return Err(PctError::MalformedPercent);
        }
        out.push(s[i]);
        i += 1;
    }
    Ok(out)
}

/// Lenient decode (Python-style): decode well-formed `%XX`, keep a malformed `%`
/// as a literal byte. Returns the bytes and whether any malformed `%` was seen.
fn decode_lenient(s: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(s.len());
    let mut malformed = false;
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            if i + 2 < s.len() {
                if let (Some(h), Some(l)) = (hex_val(s[i + 1]), hex_val(s[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                    continue;
                }
            }
            malformed = true;
            out.push(b'%');
            i += 1;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    (out, malformed)
}

/// A class of cross-decoder divergence in a percent-encoded string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// A `%` not followed by two hex digits: Python keeps it literal, Go and
    /// Node reject (Node throws).
    MalformedPercent,
    /// The decoded bytes are not valid UTF-8: Python replaces with U+FFFD, Node
    /// throws, Go keeps the raw bytes (overlong/invalid-encoding bypass).
    InvalidUtf8,
    /// A literal `+`: Go `QueryUnescape` turns it into a space; Python, Node and
    /// Go `PathUnescape` keep it.
    PlusChar,
}

/// Detect cross-decoder divergence hazards. Deduplicated and sorted; empty when
/// Go/Python/Node decode the string identically (well-formed `%XX`, valid UTF-8,
/// no `+`).
pub fn hazards(s: &[u8]) -> Vec<Hazard> {
    let mut out = Vec::new();
    let (bytes, malformed) = decode_lenient(s);
    if malformed {
        out.push(Hazard::MalformedPercent);
    }
    if core::str::from_utf8(&bytes).is_err() {
        out.push(Hazard::InvalidUtf8);
    }
    if s.contains(&b'+') {
        out.push(Hazard::PlusChar);
    }
    out.sort();
    out.dedup();
    out
}

/// True if Go/Python/Node would not all decode `s` the same way.
pub fn is_divergent(s: &[u8]) -> bool {
    !hazards(s).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_canonical() {
        assert_eq!(decode_strict(b"a%20b"), Ok(b"a b".to_vec()));
        assert_eq!(decode_strict(b"%2e%2e%2f"), Ok(b"../".to_vec()));
        assert_eq!(decode_strict(b"a+b"), Ok(b"a+b".to_vec())); // + kept literal
        assert_eq!(decode_strict(b"%ff"), Ok(alloc::vec![0xff])); // bytes, not UTF-8 checked
        assert_eq!(decode_strict(b"abc"), Ok(b"abc".to_vec()));
    }

    #[test]
    fn decode_rejects_malformed() {
        assert_eq!(decode_strict(b"%2"), Err(PctError::MalformedPercent));
        assert_eq!(decode_strict(b"%"), Err(PctError::MalformedPercent));
        assert_eq!(decode_strict(b"%gg"), Err(PctError::MalformedPercent));
        assert_eq!(decode_strict(b"100%"), Err(PctError::MalformedPercent));
    }
}
