//! The domain half of the WHATWG URL Standard's host parser: what a browser
//! does with the host of a special URL (`http:`, `https:`, `ws:`, ...).
//!
//! The URL Standard's "domain parser" is UTS #46 ToASCII with fixed flags,
//! plus three rules of its own:
//!
//! 1. With `beStrict = false` (what browsers use), an **all-ASCII** domain is
//!    returned lowercased *whatever UTS #46 says about it* ("due to web
//!    compatibility"): `xn--zz.example`, `a..b`, `_dmarc.example` and
//!    `xn--8i7caa` pass unchanged. Only non-ASCII input goes through ToASCII.
//! 2. An empty result fails.
//! 3. A result with a forbidden domain code point fails.
//!
//! Then the host parser hands a domain that "ends in a number" to the IPv4
//! parser ([`Host::EndsInNumber`]; IPv4 parsing is not part of this crate).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::uts46::{self, Config, Errors};

/// Why a browser rejects a domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DomainError {
    /// UTS #46 ToASCII failed (only possible for non-ASCII input when not strict).
    ToAscii(Errors),
    /// The result is empty.
    Empty,
    /// The result contains a forbidden domain code point.
    ForbiddenCodePoint(char),
    /// The host is not valid UTF-8 after percent-decoding.
    InvalidUtf8,
    /// The host is an IPv6 literal (`[...]`), not a domain.
    Ipv6Literal,
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DomainError::ToAscii(e) => write!(f, "UTS #46 ToASCII failed {e}"),
            DomainError::Empty => f.write_str("empty domain"),
            DomainError::ForbiddenCodePoint(c) => {
                write!(f, "forbidden domain code point U+{:04X}", *c as u32)
            }
            DomainError::InvalidUtf8 => f.write_str("percent-decoded host is not UTF-8"),
            DomainError::Ipv6Literal => f.write_str("IPv6 literal, not a domain"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DomainError {}

/// URL Standard forbidden domain code point: a forbidden host code point, a C0
/// control, `%` or U+007F.
pub fn is_forbidden_domain_code_point(c: char) -> bool {
    matches!(
        c,
        '\0' | '\t'
            | '\n'
            | '\r'
            | ' '
            | '#'
            | '/'
            | ':'
            | '<'
            | '>'
            | '?'
            | '@'
            | '['
            | '\\'
            | ']'
            | '^'
            | '|'
            | '%'
            | '\u{7F}'
    ) || (c as u32) < 0x20
}

/// URL Standard "domain parser ToASCII": UTS #46 ToASCII with CheckHyphens,
/// UseSTD3ASCIIRules and VerifyDnsLength set to `be_strict`.
pub fn domain_parser_to_ascii(domain: &str, be_strict: bool) -> Result<String, Errors> {
    let cfg = if be_strict {
        Config {
            use_std3_ascii_rules: true,
            check_hyphens: true,
            verify_dns_length: true,
            ..Config::BROWSER
        }
    } else {
        Config::BROWSER
    };
    uts46::to_ascii(domain, &cfg)
}

/// URL Standard "domain parser" (formerly "domain to ASCII"). With
/// `be_strict = false` this is exactly what a browser computes for a domain.
pub fn domain_to_ascii(domain: &str, be_strict: bool) -> Result<String, DomainError> {
    let result = if be_strict {
        domain_parser_to_ascii(domain, true).map_err(DomainError::ToAscii)?
    } else if domain.is_ascii() {
        domain.to_ascii_lowercase()
    } else {
        domain_parser_to_ascii(domain, false).map_err(DomainError::ToAscii)?
    };
    if result.is_empty() {
        return Err(DomainError::Empty);
    }
    if let Some(c) = result.chars().find(|&c| is_forbidden_domain_code_point(c)) {
        return Err(DomainError::ForbiddenCodePoint(c));
    }
    Ok(result)
}

/// Whether the URL Standard reports a validation error for `domain` (its
/// strict ToASCII fails), even when the browser accepts it.
pub fn has_validation_error(domain: &str) -> bool {
    domain_parser_to_ascii(domain, true).is_err()
}

/// URL Standard "domain to Unicode": ToUnicode with the browser flags; on any
/// error the domain is returned unchanged.
pub fn domain_to_unicode(domain: &str) -> String {
    let (s, e) = uts46::to_unicode(domain, &Config::BROWSER);
    if e.is_empty() {
        s
    } else {
        String::from(domain)
    }
}

/// URL Standard "ends in a number checker".
pub fn ends_in_a_number(ascii: &str) -> bool {
    let mut parts: Vec<&str> = ascii.split('.').collect();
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
    let b = last.as_bytes();
    b.len() >= 2
        && b[0] == b'0'
        && (b[1] == b'x' || b[1] == b'X')
        && b[2..].iter().all(|c| c.is_ascii_hexdigit())
}

/// A host the parser accepted as a domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    /// A domain, in ASCII.
    Domain(String),
    /// The ASCII domain ends in a number: the URL Standard hands it to the IPv4
    /// parser, which returns an address or fails.
    EndsInNumber(String),
}

fn percent_decode(input: &str) -> Vec<u8> {
    let b = input.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(x), Some(y)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((x * 16 + y) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// URL Standard host parser for a special, non-opaque host, up to the IPv4
/// handoff: IPv6 literals are reported, percent-encoded bytes are decoded,
/// then the domain parser runs (`beStrict = false`).
pub fn parse_host(input: &str) -> Result<Host, DomainError> {
    if input.starts_with('[') {
        return Err(DomainError::Ipv6Literal);
    }
    let bytes = percent_decode(input);
    // "UTF-8 decode without BOM or fail": a leading BOM stays (as U+FEFF, which
    // UTS #46 ignores); invalid UTF-8 fails (the domain parser would fail on U+FFFD).
    let domain = core::str::from_utf8(&bytes).map_err(|_| DomainError::InvalidUtf8)?;
    let ascii = domain_to_ascii(domain, false)?;
    if ends_in_a_number(&ascii) {
        Ok(Host::EndsInNumber(ascii))
    } else {
        Ok(Host::Domain(ascii))
    }
}
