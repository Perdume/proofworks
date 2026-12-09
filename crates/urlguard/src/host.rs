//! Host parsing and serialization (WHATWG URL Standard, section 3).

use crate::idna::{self, IdnaError};
use crate::percent::{self, EncodeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// A parsed host.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum Host {
    /// An ASCII domain (already through UTS #46 ToASCII and lowercased).
    Domain(String),
    /// An IPv4 address.
    Ipv4(u32),
    /// An IPv6 address as eight 16-bit pieces.
    Ipv6([u16; 8]),
    /// An opaque host (non-special schemes), percent-encoded.
    Opaque(String),
    /// The empty host.
    Empty,
}

/// Why host parsing failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostError {
    /// `[` without a closing `]`.
    Ipv6Unclosed,
    /// Bracketed host that is not an IPv6 address.
    InvalidIpv6,
    /// Forbidden host code point in an opaque host.
    ForbiddenHostCodePoint(char),
    /// Forbidden domain code point after ToASCII.
    ForbiddenDomainCodePoint(char),
    /// UTS #46 ToASCII failed.
    Idna(IdnaError),
    /// ToASCII returned the empty string.
    EmptyDomain,
    /// The host ends in a number but is not a valid IPv4 address.
    InvalidIpv4,
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostError::Ipv6Unclosed => f.write_str("'[' without ']'"),
            HostError::InvalidIpv6 => f.write_str("invalid IPv6 address"),
            HostError::ForbiddenHostCodePoint(c) => write!(f, "forbidden host code point U+{:04X}", *c as u32),
            HostError::ForbiddenDomainCodePoint(c) => write!(f, "forbidden domain code point U+{:04X}", *c as u32),
            HostError::Idna(e) => write!(f, "IDNA: {e}"),
            HostError::EmptyDomain => f.write_str("empty domain"),
            HostError::InvalidIpv4 => f.write_str("ends in a number but is not a valid IPv4 address"),
        }
    }
}

/// Forbidden host code point.
pub fn is_forbidden_host(c: char) -> bool {
    matches!(
        c,
        '\0' | '\t' | '\n' | '\r' | ' ' | '#' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
    )
}

/// Forbidden domain code point.
pub fn is_forbidden_domain(c: char) -> bool {
    is_forbidden_host(c) || (c as u32) <= 0x1F || c == '%' || c == '\u{7F}'
}

/// The host parser. `is_opaque` is true for non-special schemes.
pub fn parse(input: &str, is_opaque: bool) -> Result<Host, HostError> {
    if let Some(inner) = input.strip_prefix('[') {
        let Some(inner) = inner.strip_suffix(']') else {
            return Err(HostError::Ipv6Unclosed);
        };
        return parse_ipv6(inner).map(Host::Ipv6).ok_or(HostError::InvalidIpv6);
    }
    if is_opaque {
        return parse_opaque(input);
    }
    let bytes = percent::decode(input.as_bytes());
    let domain = String::from_utf8_lossy(&bytes);
    let ascii = domain_to_ascii(&domain)?;
    if ends_in_number(&ascii) {
        return parse_ipv4(&ascii).map(Host::Ipv4).ok_or(HostError::InvalidIpv4);
    }
    Ok(Host::Domain(ascii))
}

/// The "domain parser" with `beStrict = false` (URL Standard as of 2026): an
/// ASCII domain is only lowercased, whatever UTS #46 would say about its
/// `xn--` labels (web compatibility); anything else goes through UTS #46
/// ToASCII. Then the result must be non-empty and free of forbidden domain
/// code points.
pub fn domain_to_ascii(domain: &str) -> Result<String, HostError> {
    let result = if domain.is_ascii() {
        domain.to_ascii_lowercase()
    } else {
        idna::to_ascii(domain).map_err(HostError::Idna)?
    };
    if result.is_empty() {
        return Err(HostError::EmptyDomain);
    }
    if let Some(c) = result.chars().find(|&c| is_forbidden_domain(c)) {
        return Err(HostError::ForbiddenDomainCodePoint(c));
    }
    Ok(result)
}

fn parse_opaque(input: &str) -> Result<Host, HostError> {
    if let Some(c) = input.chars().find(|&c| is_forbidden_host(c)) {
        return Err(HostError::ForbiddenHostCodePoint(c));
    }
    Ok(Host::Opaque(percent::encode(input, EncodeSet::C0Control)))
}

/// "ends in a number" checker.
pub fn ends_in_number(input: &str) -> bool {
    let mut parts: Vec<&str> = input.split('.').collect();
    if parts.last() == Some(&"") {
        if parts.len() == 1 {
            return false;
        }
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    parse_ipv4_number(last).is_some()
}

/// IPv4 number parser: (value saturated at u64::MAX, validation error flag).
fn parse_ipv4_number(mut s: &str) -> Option<(u64, bool)> {
    if s.is_empty() {
        return None;
    }
    let mut radix = 10;
    let mut verr = false;
    if s.len() >= 2 && (s.starts_with("0x") || s.starts_with("0X")) {
        s = &s[2..];
        radix = 16;
        verr = true;
    } else if s.len() >= 2 && s.starts_with('0') {
        s = &s[1..];
        radix = 8;
        verr = true;
    }
    if s.is_empty() {
        return Some((0, true));
    }
    let mut v: u64 = 0;
    for c in s.chars() {
        let d = c.to_digit(radix)?;
        v = v.saturating_mul(radix as u64).saturating_add(d as u64);
    }
    Some((v, verr))
}

/// IPv4 parser. `None` is failure.
pub fn parse_ipv4(input: &str) -> Option<u32> {
    let mut parts: Vec<&str> = input.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return None;
    }
    let mut numbers: Vec<u64> = Vec::with_capacity(4);
    for p in &parts {
        numbers.push(parse_ipv4_number(p)?.0);
    }
    let (last, init) = numbers.split_last()?;
    if init.iter().any(|&n| n > 255) {
        return None;
    }
    if *last >= 256u64.pow(5 - numbers.len() as u32) {
        return None;
    }
    let mut ipv4 = *last;
    for (i, &n) in init.iter().enumerate() {
        ipv4 += n * 256u64.pow(3 - i as u32);
    }
    Some(ipv4 as u32)
}

/// IPv6 parser. `None` is failure.
pub fn parse_ipv6(input: &str) -> Option<[u16; 8]> {
    let s: Vec<char> = input.chars().collect();
    let at = |i: usize| s.get(i).copied();
    let mut addr = [0u16; 8];
    let mut piece = 0usize;
    let mut compress: Option<usize> = None;
    let mut p = 0usize;
    if at(p) == Some(':') {
        if at(p + 1) != Some(':') {
            return None;
        }
        p += 2;
        piece += 1;
        compress = Some(piece);
    }
    while at(p).is_some() {
        if piece == 8 {
            return None;
        }
        if at(p) == Some(':') {
            if compress.is_some() {
                return None;
            }
            p += 1;
            piece += 1;
            compress = Some(piece);
            continue;
        }
        let mut value: u32 = 0;
        let mut length = 0;
        while length < 4 {
            match at(p).and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    value = value * 16 + d;
                    p += 1;
                    length += 1;
                }
                None => break,
            }
        }
        if at(p) == Some('.') {
            if length == 0 {
                return None;
            }
            p -= length;
            if piece > 6 {
                return None;
            }
            let mut seen = 0;
            while at(p).is_some() {
                let mut v4: Option<u32> = None;
                if seen > 0 {
                    if at(p) == Some('.') && seen < 4 {
                        p += 1;
                    } else {
                        return None;
                    }
                }
                if !at(p).is_some_and(|c| c.is_ascii_digit()) {
                    return None;
                }
                while let Some(d) = at(p).filter(char::is_ascii_digit) {
                    let n = d as u32 - '0' as u32;
                    v4 = match v4 {
                        None => Some(n),
                        Some(0) => return None,
                        Some(x) => Some(x * 10 + n),
                    };
                    if v4? > 255 {
                        return None;
                    }
                    p += 1;
                }
                addr[piece] = (addr[piece] as u32 * 0x100 + v4?) as u16;
                seen += 1;
                if seen == 2 || seen == 4 {
                    piece += 1;
                }
            }
            if seen != 4 {
                return None;
            }
            break;
        } else if at(p) == Some(':') {
            p += 1;
            at(p)?;
        } else if at(p).is_some() {
            return None;
        }
        addr[piece] = value as u16;
        piece += 1;
    }
    if let Some(c) = compress {
        let mut swaps = piece - c;
        piece = 7;
        while piece != 0 && swaps > 0 {
            addr.swap(piece, c + swaps - 1);
            piece -= 1;
            swaps -= 1;
        }
    } else if piece != 8 {
        return None;
    }
    Some(addr)
}

/// IPv6 serializer (without brackets).
pub fn ipv6_to_string(addr: &[u16; 8], out: &mut String) {
    // first longest run of two or more zero pieces
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < 8 {
        if addr[i] == 0 {
            let start = i;
            while i < 8 && addr[i] == 0 {
                i += 1;
            }
            let len = i - start;
            if len >= 2 && best.is_none_or(|(_, l)| len > l) {
                best = Some((start, len));
            }
        } else {
            i += 1;
        }
    }
    let compress = best.map(|(s, _)| s);
    let mut ignore0 = false;
    for (idx, &piece) in addr.iter().enumerate() {
        if ignore0 && piece == 0 {
            continue;
        }
        ignore0 = false;
        if compress == Some(idx) {
            out.push_str(if idx == 0 { "::" } else { ":" });
            ignore0 = true;
            continue;
        }
        let _ = write!(out, "{piece:x}");
        if idx != 7 {
            out.push(':');
        }
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Host::Domain(s) | Host::Opaque(s) => f.write_str(s),
            Host::Ipv4(a) => write!(f, "{}.{}.{}.{}", a >> 24, (a >> 16) & 255, (a >> 8) & 255, a & 255),
            Host::Ipv6(a) => {
                let mut s = String::new();
                ipv6_to_string(a, &mut s);
                write!(f, "[{s}]")
            }
            Host::Empty => Ok(()),
        }
    }
}

impl Host {
    /// The serialized host (`hostname` getter form).
    pub fn serialize(&self) -> String {
        self.to_string()
    }
}
