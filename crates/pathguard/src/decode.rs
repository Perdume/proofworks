//! Percent-decoders that path handlers run before or after their checks.
//!
//! A check that looks for `..` before decoding passes `%2e%2e/`; a check
//! that decodes once passes `%252e%252e/` to code that decodes again. Each
//! function here is one runtime's decoder, compared with it in the oracle
//! corpus.

use alloc::string::String;
use alloc::vec::Vec;

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn pct(b: &[u8], i: usize) -> Option<u8> {
    if b.get(i) != Some(&b'%') {
        return None;
    }
    Some(hex(*b.get(i + 1)?)? << 4 | hex(*b.get(i + 2)?)?)
}

/// Python `urllib.parse.unquote(s)`: valid `%XX` escapes become bytes,
/// decoded as UTF-8 with U+FFFD for invalid sequences; malformed escapes are
/// kept. Runs of non-ASCII text are copied unchanged.
pub fn lenient(s: &str) -> String {
    if !s.contains('%') {
        return String::from(s);
    }
    let mut out = String::new();
    let mut run: Vec<u8> = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii() {
            out.push_str(&String::from_utf8_lossy(&run));
            run.clear();
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        } else if let Some(v) = pct(b, i) {
            run.push(v);
            i += 3;
        } else {
            run.push(b[i]);
            i += 1;
        }
    }
    out.push_str(&String::from_utf8_lossy(&run));
    out
}

/// Why a strict decoder refused its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// `%` not followed by two hex digits.
    Malformed,
    /// The escapes decode to bytes that are not UTF-8 (JavaScript only).
    NotUtf8,
}

/// JavaScript `decodeURIComponent(s)`: every escape decodes; a malformed
/// escape or escapes that do not form UTF-8 throw `URIError`.
pub fn uri_component(s: &str) -> Result<String, DecodeError> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let lead = pct(b, i).ok_or(DecodeError::Malformed)?;
        i += 3;
        let n = match lead {
            0x00..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return Err(DecodeError::NotUtf8),
        };
        let mut seq = alloc::vec![lead];
        for _ in 1..n {
            let c = pct(b, i).ok_or(DecodeError::NotUtf8)?;
            if c & 0xc0 != 0x80 {
                return Err(DecodeError::NotUtf8);
            }
            seq.push(c);
            i += 3;
        }
        core::str::from_utf8(&seq).map_err(|_| DecodeError::NotUtf8)?;
        out.extend_from_slice(&seq);
    }
    Ok(String::from_utf8(out).expect("escapes and input are UTF-8"))
}

/// Go `url.PathUnescape(s)`: escapes decode to raw bytes (which need not be
/// UTF-8); a malformed escape is an error. `+` stays `+`.
pub fn go_path_unescape(s: &str) -> Result<Vec<u8>, DecodeError> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(pct(b, i).ok_or(DecodeError::Malformed)?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// Java `URLDecoder.decode(s, UTF_8)`: `+` becomes a space, runs of escapes
/// decode as UTF-8 with U+FFFD for invalid bytes (Java's own replacement
/// rule, see [`java_utf8_lossy`]), a malformed escape throws
/// `IllegalArgumentException`. Like `Integer.parseInt`, an escape may carry
/// a sign: `%+f` is byte 0x0f, `%-1` throws. (Non-ASCII digits, which
/// `parseInt` also accepts, are treated as malformed here.)
pub fn java_url_decoder(s: &str) -> Result<String, DecodeError> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    let parse = |w: &[u8]| -> Result<u8, DecodeError> {
        let (neg, digits) = match w {
            [b'+', d @ ..] => (false, d),
            [b'-', d @ ..] => (true, d),
            d => (false, d),
        };
        if digits.is_empty() {
            return Err(DecodeError::Malformed);
        }
        let mut v: u8 = 0;
        for &d in digits {
            v = v * 16 + hex(d).ok_or(DecodeError::Malformed)?;
        }
        if neg && v != 0 {
            return Err(DecodeError::Malformed);
        }
        Ok(v)
    };
    while i < b.len() {
        match b[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                let mut bytes = Vec::new();
                while i + 2 < b.len() && b[i] == b'%' {
                    bytes.push(parse(&b[i + 1..i + 3])?);
                    i += 3;
                }
                if i < b.len() && b[i] == b'%' {
                    return Err(DecodeError::Malformed);
                }
                out.extend_from_slice(java_utf8_lossy(&bytes).as_bytes());
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8(out).expect("input and replacement text are UTF-8"))
}

/// Java's `new String(bytes, UTF_8)`: invalid UTF-8 becomes U+FFFD, but not
/// always one per maximal subpart as Rust and Python do: an encoded
/// surrogate (`ED A0 80`) is one U+FFFD, and a truncated 4-byte sequence at
/// the end swallows its continuation bytes.
pub fn java_utf8_lossy(src: &[u8]) -> String {
    const REPL: char = '\u{fffd}';
    let cont = |b: u8| b & 0xc0 == 0x80;
    let mal3 = |b1: u8, b2: u8| (b1 == 0xe0 && b2 & 0xe0 == 0x80) || !cont(b2);
    let mal4_2 =
        |b1: u8, b2: u8| (b1 == 0xf0 && !(0x90..=0xbf).contains(&b2)) || (b1 == 0xf4 && b2 & 0xf0 != 0x80) || !cont(b2);
    let mut out = String::with_capacity(src.len());
    let sl = src.len();
    let mut sp = 0;
    while sp < sl {
        let b1 = src[sp];
        sp += 1;
        match b1 {
            0x00..=0x7f => out.push(b1 as char),
            0xc2..=0xdf => {
                if sp < sl {
                    let b2 = src[sp];
                    if cont(b2) {
                        sp += 1;
                        out.push(char::from_u32(u32::from(b1 & 0x1f) << 6 | u32::from(b2 & 0x3f)).unwrap());
                    } else {
                        out.push(REPL);
                    }
                    continue;
                }
                out.push(REPL);
                break;
            }
            0xe0..=0xef => {
                if sp + 1 < sl {
                    let (b2, b3) = (src[sp], src[sp + 1]);
                    if mal3(b1, b2) || !cont(b3) {
                        out.push(REPL);
                        sp += if mal3(b1, b2) { 0 } else { 1 };
                    } else {
                        sp += 2;
                        let c = u32::from(b1 & 0x0f) << 12 | u32::from(b2 & 0x3f) << 6 | u32::from(b3 & 0x3f);
                        out.push(char::from_u32(c).unwrap_or(REPL));
                    }
                    continue;
                }
                if sp < sl && mal3(b1, src[sp]) {
                    out.push(REPL);
                    continue;
                }
                out.push(REPL);
                break;
            }
            0xf0..=0xf7 => {
                if sp + 2 < sl {
                    let (b2, b3, b4) = (src[sp], src[sp + 1], src[sp + 2]);
                    let uc = u32::from(b1 & 0x07) << 18
                        | u32::from(b2 & 0x3f) << 12
                        | u32::from(b3 & 0x3f) << 6
                        | u32::from(b4 & 0x3f);
                    if !cont(b2) || !cont(b3) || !cont(b4) || !(0x10000..=0x10ffff).contains(&uc) {
                        out.push(REPL);
                        // Skip 1, 2 or 3 bytes from b1 (malformed4).
                        sp += if b1 > 0xf4 || mal4_2(b1, b2) {
                            0
                        } else if !cont(b3) {
                            1
                        } else {
                            2
                        };
                    } else {
                        sp += 3;
                        out.push(char::from_u32(uc).unwrap());
                    }
                    continue;
                }
                if b1 > 0xf4 || (sp < sl && mal4_2(b1, src[sp])) {
                    out.push(REPL);
                    continue;
                }
                sp += 1;
                out.push(REPL);
                if sp < sl && !cont(src[sp]) {
                    continue;
                }
                break;
            }
            _ => out.push(REPL),
        }
    }
    out
}
