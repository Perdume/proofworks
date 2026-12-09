//! Reject-if-ambiguous URL check.
//!
//! [`check`] accepts a URL only if it lies in a canonical subset on which
//! WHATWG (browsers, `fetch`), Go `net/url`, Python `urllib.parse`, urllib3
//! `parse_url` and the destination of Python `requests` all agree on the
//! host and port. Everything else is rejected with a stable [`Rule`] code,
//! so a filter that calls `check` first can use any of those parsers
//! afterwards without a confusion gap. (requests only fetches http and
//! https; for `ws`, `wss` and `ftp` the guarantee covers the others.)
//!
//! The subset (all of it must hold):
//! * printable ASCII only (no space, no controls, no non-ASCII);
//! * only RFC 3986 characters; no `\`; every `%` starts a `%XX` escape;
//! * `scheme://authority`, scheme from the allowed list (case-insensitive);
//! * no userinfo (`@` in the authority);
//! * host: a canonical RFC 5952 IPv6 literal in brackets, or a canonical
//!   dotted-quad IPv4 address, or a name of non-empty labels made of
//!   `A-Z a-z 0-9 - _`, at most 63 octets each, whose last label is not a
//!   number (WHATWG would read `1.2.3`, `0x7f`, `2130706433` as IPv4
//!   addresses);
//! * port: empty or absent is not allowed after a `:`; 1 to 65535, written
//!   with 1 to 5 digits and no leading zero (so no port 0);
//! * `xn--` labels must be valid IDNA that round-trips (old and new WHATWG
//!   parsers then agree);
//! * `[` `]` only around an IPv6 host; at most one `#`.
//!
//! Soundness is checked, not assumed: `tests/soundness.rs` runs the five
//! parser models (bit-exact against the real libraries) on every accepted
//! input of a bounded-exhaustive authority grammar and random URLs, and
//! `make verify-full` re-checks accepted inputs against the real parsers.

use crate::confusion::{key_of_host, HostKey};
use crate::host::{ends_in_number, ipv6_to_string, parse_ipv6};
use crate::idna;
use crate::models::python;
use crate::url::{default_port, Url};
use alloc::string::String;
use core::fmt;

/// Why [`check`] rejected a URL. Codes are stable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// U01: a code point outside printable ASCII (or a space).
    NonAscii(char),
    /// U02: a C0 control, DEL or space.
    Control(char),
    /// U03: a backslash (WHATWG reads it as `/` in special URLs).
    Backslash,
    /// U04: `%` not followed by two hex digits.
    BadPercent,
    /// U05: scheme missing or not in the allowed list.
    Scheme,
    /// U06: no `//` authority after the scheme.
    NoAuthority,
    /// U07: userinfo (`@` in the authority).
    Userinfo,
    /// U08: empty host.
    EmptyHost,
    /// U09: a host character outside `A-Z a-z 0-9 - _ .`.
    HostChar(char),
    /// U10: the host ends in a number but is not a canonical dotted quad.
    NumericHost,
    /// U11: an empty label (leading, trailing or doubled dot).
    EmptyLabel,
    /// U12: an IPv6 literal that is not in canonical RFC 5952 form.
    Ipv6,
    /// U13: an empty, non-decimal, zero, zero-padded or out-of-range port
    /// (requests replaces port 0 with the scheme's default port).
    Port,
    /// U14: a character RFC 3986 does not allow here.
    Char(char),
    /// U15: an `xn--` label that is not valid IDNA. The 2026 URL Standard
    /// passes ASCII hosts through, but earlier WHATWG parsers (Node 22,
    /// older browsers) run UTS #46 on them and fail.
    Punycode,
    /// U16: a host label longer than 63 octets (requests refuses it before
    /// connecting; WHATWG and the other parsers accept it).
    LongLabel,
}

impl Rule {
    /// Stable code, `U01`..`U16`.
    pub fn code(self) -> &'static str {
        match self {
            Rule::NonAscii(_) => "U01",
            Rule::Control(_) => "U02",
            Rule::Backslash => "U03",
            Rule::BadPercent => "U04",
            Rule::Scheme => "U05",
            Rule::NoAuthority => "U06",
            Rule::Userinfo => "U07",
            Rule::EmptyHost => "U08",
            Rule::HostChar(_) => "U09",
            Rule::NumericHost => "U10",
            Rule::EmptyLabel => "U11",
            Rule::Ipv6 => "U12",
            Rule::Port => "U13",
            Rule::Char(_) => "U14",
            Rule::Punycode => "U15",
            Rule::LongLabel => "U16",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", self.code())?;
        match self {
            Rule::NonAscii(c) => write!(f, "non-ASCII code point U+{:04X}", *c as u32),
            Rule::Control(c) => write!(f, "control or space U+{:04X}", *c as u32),
            Rule::Backslash => f.write_str("backslash"),
            Rule::BadPercent => f.write_str("'%' not followed by two hex digits"),
            Rule::Scheme => f.write_str("scheme missing or not allowed"),
            Rule::NoAuthority => f.write_str("no '//' authority"),
            Rule::Userinfo => f.write_str("userinfo ('@' in authority)"),
            Rule::EmptyHost => f.write_str("empty host"),
            Rule::HostChar(c) => write!(f, "host character {c:?}"),
            Rule::NumericHost => f.write_str("numeric host that is not a canonical dotted quad"),
            Rule::EmptyLabel => f.write_str("empty host label"),
            Rule::Ipv6 => f.write_str("IPv6 literal not in canonical RFC 5952 form"),
            Rule::Port => f.write_str("port must be 1-65535, 1-5 digits, no leading zero"),
            Rule::Char(c) => write!(f, "character {c:?} not allowed here"),
            Rule::Punycode => f.write_str("xn-- label that is not valid IDNA"),
            Rule::LongLabel => f.write_str("host label longer than 63 octets"),
        }
    }
}

/// An accepted URL: the one reading every parser agrees on.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The WHATWG parse.
    pub url: Url,
    /// The host every parser extracts.
    pub host: HostKey,
    /// The effective port every parser uses.
    pub port: u16,
}

/// The default allowed schemes.
pub const HTTP_SCHEMES: &[&str] = &["http", "https"];

fn is_rfc3986(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'?' | b'#' | b'[' | b']' | b'@' | b'!' | b'$' | b'&' | b'\'' | b'('
                | b')' | b'*' | b'+' | b',' | b';' | b'=' | b'%'
        )
}

/// Accept `input` only if WHATWG, Go `net/url`, Python `urllib.parse`,
/// urllib3 and requests read the same host and port. `schemes` are lowercase scheme names with a
/// default port (`http`, `https`, `ws`, `wss`, `ftp`).
pub fn check(input: &str, schemes: &[&str]) -> Result<Checked, Rule> {
    for c in input.chars() {
        if !c.is_ascii() {
            return Err(Rule::NonAscii(c));
        }
        if c <= ' ' || c == '\u{7f}' {
            return Err(Rule::Control(c));
        }
        if c == '\\' {
            return Err(Rule::Backslash);
        }
    }
    let b = input.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'%' && !(i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit()) {
            return Err(Rule::BadPercent);
        }
        if !is_rfc3986(c) {
            return Err(Rule::Char(c as char));
        }
    }
    if b.iter().filter(|&&c| c == b'#').count() > 1 {
        return Err(Rule::Char('#'));
    }
    let colon = input.find(':').ok_or(Rule::Scheme)?;
    let scheme = input[..colon].to_ascii_lowercase();
    if !schemes.contains(&scheme.as_str()) || default_port(&scheme).is_none() {
        return Err(Rule::Scheme);
    }
    let rest = input[colon + 1..].strip_prefix("//").ok_or(Rule::NoAuthority)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if tail.contains(['[', ']']) {
        return Err(Rule::Char(if tail.contains('[') { '[' } else { ']' }));
    }
    if authority.contains('@') {
        return Err(Rule::Userinfo);
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']').ok_or(Rule::Ipv6)?;
        let lit = &inner[..close];
        let after = &inner[close + 1..];
        let addr = parse_ipv6(lit).ok_or(Rule::Ipv6)?;
        let mut canon = String::new();
        ipv6_to_string(&addr, &mut canon);
        if canon != lit {
            return Err(Rule::Ipv6);
        }
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or(Rule::Char(p.chars().next().unwrap_or(']')))?),
        };
        (&authority[..close + 2], port)
    } else {
        if authority.contains(['[', ']']) {
            return Err(Rule::Char(if authority.contains('[') { '[' } else { ']' }));
        }
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return Err(Rule::EmptyHost);
    }
    if !host.starts_with('[') {
        if let Some(c) = host.chars().find(|&c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))) {
            return Err(Rule::HostChar(c));
        }
        if host.split('.').any(str::is_empty) {
            return Err(Rule::EmptyLabel);
        }
        if host.split('.').any(|l| l.len() > 63) {
            return Err(Rule::LongLabel);
        }
        let lower = host.to_ascii_lowercase();
        if ends_in_number(&lower) && python::ipv4(host).is_none() {
            return Err(Rule::NumericHost);
        }
        if lower.split('.').any(|l| l.starts_with("xn--")) && idna::to_ascii(&lower).as_deref() != Ok(lower.as_str()) {
            return Err(Rule::Punycode);
        }
    }
    if let Some(p) = port {
        if p.is_empty() || p.len() > 5 || !p.bytes().all(|d| d.is_ascii_digit()) || p.starts_with('0') {
            return Err(Rule::Port);
        }
        if p.parse::<u32>().map_err(|_| Rule::Port)? > 65535 {
            return Err(Rule::Port);
        }
    }
    // The subset is built so that this cannot fail; if it ever did, reject.
    let url = Url::parse(input).map_err(|_| Rule::Scheme)?;
    let port = url.port_or_default().ok_or(Rule::Port)?;
    Ok(Checked { host: key_of_host(url.host()), port, url })
}
