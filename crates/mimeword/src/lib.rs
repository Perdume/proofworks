//! Zero-dependency decoder for **RFC 2047 "encoded-words"** —
//! `=?charset?B?…?=` and `=?charset?Q?…?=` — matching Python's
//! `email.header.decode_header` byte for byte.
//!
//! Encoded-words are how non-ASCII text (and raw bytes) travel in email header
//! fields like `Subject:` and `From:`. [`decode_header`] splits a header value
//! into a sequence of segments, each the decoded **bytes** plus the **charset**
//! that was declared (or `None` for the plain-text runs between encoded-words).
//! It deliberately does *not* transcode to UTF-8 — the charset name is returned
//! so the caller can, exactly as `decode_header` does.
//!
//! The behavior is a faithful port of CPython's `email.header.decode_header`
//! (with `email.quoprimime.header_decode` and the lenient `binascii.a2b_base64`
//! it relies on), including the fiddly parts:
//!
//! - **`B` is lenient base64**: non-alphabet bytes are skipped, missing padding
//!   is added, and `"bad***"` decodes rather than erroring.
//! - **`Q` is RFC 2047's "Q"**: `_` is a space, `=XX` is a byte, anything else
//!   is literal (this is *not* quoted-printable — no soft breaks).
//! - **Whitespace between two adjacent encoded-words is dropped**; whitespace
//!   around plain text is kept.
//! - **Consecutive same-charset words are merged** into one segment.
//! - An unknown encoding or a malformed `=?…?=` is left as literal text, and a
//!   header with no encoded-word at all comes back as a single `None` segment.
//!
//! The crate is `#![no_std]` (+`alloc`), forbids non-memory-safe code, and has
//! zero external dependencies.
//!
//! # Examples
//! ```
//! use mimeword::{decode_header, Segment};
//! let segs = decode_header(b"=?utf-8?Q?caf=C3=A9?=").unwrap();
//! assert_eq!(segs, vec![Segment { bytes: vec![b'c', b'a', b'f', 0xc3, 0xa9], charset: Some("utf-8".into()) }]);
//!
//! let segs = decode_header(b"a =?utf-8?B?Y2Fmw6k=?= b").unwrap();
//! assert_eq!(segs.len(), 3); // "a ", the word, " b"
//! assert_eq!(segs[1].charset.as_deref(), Some("utf-8"));
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// One decoded piece of a header: the raw decoded `bytes` and the declared
/// `charset` (lower-cased), or `None` for a plain-text run.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Segment {
    pub bytes: Vec<u8>,
    pub charset: Option<String>,
}

/// Why a header could not be decoded. Mirrors the one error
/// `decode_header` raises.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum HeaderError {
    /// A `B`-encoded word's base64 could not be decoded (`binascii.Error`).
    Base64,
}

/// An intermediate "word": a run of text with its encoding+charset, or plain
/// text (`enc == None`).
struct Word {
    text: Vec<u8>,
    enc: Option<u8>, // b'q' or b'b'
    charset: Option<String>,
}

/// Decode an RFC 2047 header value, matching `email.header.decode_header`.
pub fn decode_header(header: &[u8]) -> Result<Vec<Segment>, HeaderError> {
    // If there is no encoded-word anywhere, return the whole thing verbatim.
    if !has_encoded_word(header) {
        return Ok(alloc::vec![Segment { bytes: header.to_vec(), charset: None }]);
    }

    // Parse into words, line by line (str.splitlines semantics).
    let mut words: Vec<Word> = Vec::new();
    for line in split_lines(header) {
        let mut first = true;
        let mut pos = 0usize;
        while pos <= line.len() {
            // Find the next encoded-word at or after `pos`.
            match find_encoded_word(line, pos) {
                Some((start, end, cs, enc, encoded)) => {
                    let mut unenc = &line[pos..start];
                    if first {
                        unenc = lstrip_ascii_ws(unenc);
                        first = false;
                    }
                    if !unenc.is_empty() {
                        words.push(Word { text: unenc.to_vec(), enc: None, charset: None });
                    }
                    words.push(Word {
                        text: encoded.to_vec(),
                        enc: Some(enc),
                        charset: Some(ascii_lower(cs)),
                    });
                    pos = end;
                }
                None => {
                    let mut unenc = &line[pos..];
                    if first {
                        unenc = lstrip_ascii_ws(unenc);
                    }
                    if !unenc.is_empty() {
                        words.push(Word { text: unenc.to_vec(), enc: None, charset: None });
                    }
                    break;
                }
            }
        }
    }

    // Drop a whitespace-only plain word sitting between two encoded words.
    let mut drop = alloc::vec![false; words.len()];
    for n in 2..words.len() {
        if words[n].enc.is_some()
            && words[n - 2].enc.is_some()
            && words[n - 1].enc.is_none()
            && !words[n - 1].text.is_empty()
            && words[n - 1].text.iter().all(|&b| is_ascii_space(b))
        {
            drop[n - 1] = true;
        }
    }

    // Decode each word to (bytes, charset).
    let mut decoded: Vec<(Vec<u8>, Option<String>)> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if drop[i] {
            continue;
        }
        match w.enc {
            None => decoded.push((w.text.clone(), w.charset.clone())),
            Some(b'q') => decoded.push((q_decode(&w.text), w.charset.clone())),
            Some(_ /* b'b' */) => {
                let bytes = b_decode(&w.text)?;
                decoded.push((bytes, w.charset.clone()));
            }
        }
    }

    // Collapse consecutive same-charset runs.
    let mut out: Vec<Segment> = Vec::new();
    let mut last: Option<(Vec<u8>, Option<String>)> = None;
    for (word, charset) in decoded {
        match last.take() {
            None => last = Some((word, charset)),
            Some((mut lw, lc)) => {
                if charset != lc {
                    out.push(Segment { bytes: lw, charset: lc });
                    last = Some((word, charset));
                } else {
                    if lc.is_none() {
                        lw.push(b' ');
                    }
                    lw.extend_from_slice(&word);
                    last = Some((lw, lc));
                }
            }
        }
    }
    if let Some((w, c)) = last {
        out.push(Segment { bytes: w, charset: c });
    }
    Ok(out)
}

/// `str.splitlines()` for the ASCII line boundaries email headers use.
fn split_lines(s: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < s.len() {
        let b = s[i];
        // \n \v \f \r \x1c \x1d \x1e  (and \r\n as one break)
        if b == b'\n' || b == 0x0b || b == 0x0c || b == b'\r' || b == 0x1c || b == 0x1d || b == 0x1e {
            lines.push(&s[start..i]);
            if b == b'\r' && i + 1 < s.len() && s[i + 1] == b'\n' {
                i += 1;
            }
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < s.len() {
        lines.push(&s[start..]);
    } else if start == s.len() && s.is_empty() {
        // no lines
    }
    lines
}

/// Is there any `=?cs?[qQbB]?…?=` anywhere in `s`? (Checked per line, since the
/// `ecre` regex's `.` never crosses a newline.)
fn has_encoded_word(s: &[u8]) -> bool {
    split_lines(s).iter().any(|line| find_encoded_word(line, 0).is_some())
}

/// Find the leftmost encoded-word at or after `from` in `line`.
/// Returns `(start, end, charset, enc_lower, encoded)` where `end` is just past
/// the closing `?=`. Mirrors the non-greedy `ecre` regex.
fn find_encoded_word(line: &[u8], from: usize) -> Option<(usize, usize, &[u8], u8, &[u8])> {
    let n = line.len();
    let mut i = from;
    while i + 1 < n {
        if line[i] == b'=' && line[i + 1] == b'?' {
            // charset = run of non-'?' up to the next '?'
            let cs_start = i + 2;
            let mut k = cs_start;
            while k < n && line[k] != b'?' {
                k += 1;
            }
            if k < n {
                // k is at the '?' after charset; need encoding then '?'
                let enc_pos = k + 1;
                if enc_pos + 1 < n
                    && matches!(line[enc_pos], b'q' | b'Q' | b'b' | b'B')
                    && line[enc_pos + 1] == b'?'
                {
                    // encoded = shortest run up to the first '?='
                    let e_start = enc_pos + 2;
                    let mut m = e_start;
                    while m + 1 < n {
                        if line[m] == b'?' && line[m + 1] == b'=' {
                            let enc = line[enc_pos].to_ascii_lowercase();
                            return Some((i, m + 2, &line[cs_start..k], enc, &line[e_start..m]));
                        }
                        m += 1;
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn lstrip_ascii_ws(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() && is_ascii_space(s[i]) {
        i += 1;
    }
    &s[i..]
}

fn is_ascii_space(b: u8) -> bool {
    matches!(b, 0x09 | 0x0a | 0x0b | 0x0c | 0x0d | 0x1c | 0x1d | 0x1e | 0x1f | 0x20)
}

fn ascii_lower(s: &[u8]) -> String {
    s.iter().map(|&b| b.to_ascii_lowercase() as char).collect()
}

/// RFC 2047 "Q" decode: `_` -> space, `=XX` -> byte, else literal.
fn q_decode(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'_' {
            out.push(b' ');
            i += 1;
        } else if b == b'=' && i + 2 < s.len() && is_hex(s[i + 1]) && is_hex(s[i + 2]) {
            out.push((hexval(s[i + 1]) << 4) | hexval(s[i + 2]));
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// Lenient base64 decode matching `binascii.a2b_base64(strict_mode=False)`,
/// with the length padding `decode_header` applies first.
fn b_decode(encoded: &[u8]) -> Result<Vec<u8>, HeaderError> {
    // Postel's law padding on the raw length.
    let mut data = encoded.to_vec();
    let paderr = data.len() % 4;
    if paderr != 0 {
        for _ in 0..(4 - paderr) {
            data.push(b'=');
        }
    }
    a2b_base64_lenient(&data).map_err(|_| HeaderError::Base64)
}

fn a2b_base64_lenient(s: &[u8]) -> Result<Vec<u8>, ()> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    let mut quad_pos: i32 = 0;
    let mut leftchar: u32 = 0;
    let mut pads: i32 = 0;
    for &ch in s {
        if ch == b'=' {
            if quad_pos >= 2 {
                pads += 1;
                if quad_pos + pads >= 4 {
                    return Ok(out);
                }
            }
            continue;
        }
        let v = B64REV[ch as usize];
        if v >= 64 {
            continue; // non-strict: skip non-alphabet bytes
        }
        pads = 0;
        let v = v as u32;
        match quad_pos {
            0 => {
                quad_pos = 1;
                leftchar = v;
            }
            1 => {
                quad_pos = 2;
                out.push(((leftchar << 2) | (v >> 4)) as u8);
                leftchar = v & 0x0f;
            }
            2 => {
                quad_pos = 3;
                out.push(((leftchar << 4) | (v >> 2)) as u8);
                leftchar = v & 0x03;
            }
            _ => {
                quad_pos = 0;
                out.push(((leftchar << 6) | v) as u8);
                leftchar = 0;
            }
        }
    }
    if quad_pos != 0 {
        return Err(());
    }
    Ok(out)
}

const fn b64rev() -> [u8; 256] {
    let mut t = [255u8; 256];
    let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut i = 0;
    while i < 64 {
        t[alpha[i] as usize] = i as u8;
        i += 1;
    }
    t
}
static B64REV: [u8; 256] = b64rev();

fn is_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'A'..=b'F').contains(&b) || (b'a'..=b'f').contains(&b)
}

fn hexval(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'A'..=b'F' => b - b'A' + 10,
        b'a'..=b'f' => b - b'a' + 10,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(b: &[u8], c: Option<&str>) -> Segment {
        Segment { bytes: b.to_vec(), charset: c.map(|s| s.into()) }
    }

    #[test]
    fn examples() {
        assert_eq!(decode_header(b"plain ascii").unwrap(), alloc::vec![seg(b"plain ascii", None)]);
        assert_eq!(decode_header(b"=?utf-8?B?Y2Fmw6k=?=").unwrap(), alloc::vec![seg(&[b'c', b'a', b'f', 0xc3, 0xa9], Some("utf-8"))]);
        assert_eq!(decode_header(b"=?utf-8?Q?caf=C3=A9?=").unwrap(), alloc::vec![seg(&[b'c', b'a', b'f', 0xc3, 0xa9], Some("utf-8"))]);
        assert_eq!(decode_header(b"=?utf-8?q?a_b?=").unwrap(), alloc::vec![seg(b"a b", Some("utf-8"))]);
    }

    #[test]
    fn merge_and_whitespace() {
        assert_eq!(
            decode_header(b"=?ISO-8859-1?Q?Hello?= =?ISO-8859-1?Q?World?=").unwrap(),
            alloc::vec![seg(b"HelloWorld", Some("iso-8859-1"))]
        );
        assert_eq!(
            decode_header(b"a =?utf-8?B?Y2Fmw6k=?= b").unwrap(),
            alloc::vec![seg(b"a ", None), seg(&[b'c', b'a', b'f', 0xc3, 0xa9], Some("utf-8")), seg(b" b", None)]
        );
    }

    #[test]
    fn edges() {
        assert_eq!(decode_header(b"=?utf-8?X?zzz?=").unwrap(), alloc::vec![seg(b"=?utf-8?X?zzz?=", None)]);
        assert_eq!(decode_header(b"=?utf-8?B?Y2Fmw6k?=").unwrap(), alloc::vec![seg(&[b'c', b'a', b'f', 0xc3, 0xa9], Some("utf-8"))]);
        assert_eq!(decode_header(b"=?utf-8?B?bad***?=").unwrap(), alloc::vec![seg(&[b'm', 0xa7], Some("utf-8"))]);
        assert_eq!(decode_header(b"no =?closing").unwrap(), alloc::vec![seg(b"no =?closing", None)]);
    }
}
