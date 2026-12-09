//! Parser-confusion analysis: which host does each parser extract?
//!
//! The WHATWG reading is what browsers and `fetch`/undici connect to; the
//! `requests` reading is where Python's `requests` connects. The other
//! readings are what an SSRF filter written with Go `net/url`, Python
//! `urllib.parse` or urllib3 `parse_url` checks. When a filter's reading
//! and the client's reading differ, the filter checks one host and the
//! request goes to another.

use crate::host::{self, Host};
use crate::models::{go, python, requests, urllib3};
use crate::url::{default_port, ParseError, Url};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// A host, normalized so that equal keys mean "same destination":
/// IP addresses by value, names by ASCII-lowercased text.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum HostKey {
    /// IPv4 address.
    Ipv4(u32),
    /// IPv6 address.
    Ipv6(u128),
    /// A name (ASCII lowercased; non-ASCII text kept as is).
    Name(String),
    /// Bytes that are not UTF-8 (Go can produce these from `%XX`).
    Bytes(Vec<u8>),
    /// No host.
    Empty,
}

impl fmt::Display for HostKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostKey::Ipv4(a) => write!(f, "{}", Host::Ipv4(*a)),
            HostKey::Ipv6(a) => write!(f, "{}", Host::Ipv6(u128_to_pieces(*a))),
            HostKey::Name(s) => write_visible(f, s),
            HostKey::Bytes(b) => {
                for chunk in b.utf8_chunks() {
                    f.write_str(chunk.valid())?;
                    for x in chunk.invalid() {
                        write!(f, "\\x{x:02x}")?;
                    }
                }
                Ok(())
            }
            HostKey::Empty => f.write_str("(none)"),
        }
    }
}

fn write_visible(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    for c in s.chars() {
        if c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{feff}') {
            write!(f, "\\u{{{:x}}}", c as u32)?;
        } else {
            write!(f, "{c}")?;
        }
    }
    Ok(())
}

fn bytes_text(b: &[u8]) -> String {
    let mut o = String::new();
    for chunk in b.utf8_chunks() {
        o.push_str(chunk.valid());
        for x in chunk.invalid() {
            o.push_str(&alloc::format!("\\x{x:02x}"));
        }
    }
    o
}

fn pieces_to_u128(p: &[u16; 8]) -> u128 {
    p.iter().fold(0u128, |a, &x| a << 16 | x as u128)
}

fn u128_to_pieces(v: u128) -> [u16; 8] {
    let mut p = [0u16; 8];
    for (i, x) in p.iter_mut().enumerate() {
        *x = (v >> (16 * (7 - i))) as u16;
    }
    p
}

/// Normalize a host *string* the way a backend filter would read it:
/// a strict dotted-quad is an IPv4 address, a valid IPv6 text (no zone) is
/// an IPv6 address, anything else is a name.
pub fn key_of_text(h: &[u8]) -> HostKey {
    if h.is_empty() {
        return HostKey::Empty;
    }
    let Ok(s) = core::str::from_utf8(h) else { return HostKey::Bytes(h.to_vec()) };
    if let Some(v4) = python::ipv4(s) {
        return HostKey::Ipv4(v4);
    }
    if s.contains(':') {
        if let Some(v6) = host::parse_ipv6(s) {
            return HostKey::Ipv6(pieces_to_u128(&v6));
        }
    }
    HostKey::Name(s.to_ascii_lowercase())
}

/// glibc `__inet_aton_exact`, the IPv4 literal parser of `getaddrinfo`
/// (musl and the BSDs accept the same forms): one to four dot-separated
/// parts, each a C integer (`0x` hex, leading `0` octal, else decimal); every
/// part but the last is one byte, the last fills the remaining bytes. So a
/// client that resolves `127.1`, `0x7f.1` or `2130706433` connects to
/// 127.0.0.1 without any DNS query.
pub fn inet_aton(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut head: Vec<u32> = Vec::new();
    let last = loop {
        if !b.get(i)?.is_ascii_digit() {
            return None;
        }
        // strtoul(cp, &end, 0)
        let (radix, start) = if b[i] == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X')) && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit) {
            (16, i + 2)
        } else if b[i] == b'0' {
            (8, i)
        } else {
            (10, i)
        };
        let mut v: u64 = 0;
        i = start;
        while let Some(d) = b.get(i).and_then(|&c| (c as char).to_digit(radix)) {
            v = v.saturating_mul(radix as u64).saturating_add(d as u64);
            i += 1;
        }
        if v > 0xffff_ffff {
            return None;
        }
        if b.get(i) != Some(&b'.') {
            break v as u32;
        }
        if head.len() > 2 || v > 0xff {
            return None;
        }
        head.push(v as u32);
        i += 1;
    };
    if i != b.len() || last > [u32::MAX, 0xff_ffff, 0xffff, 0xff][head.len()] {
        return None;
    }
    Some(head.iter().enumerate().fold(last, |a, (k, &x)| a | x << (24 - 8 * k)))
}

/// Normalize the host a *client* hands to `getaddrinfo`: a numeric host is
/// the address the resolver reads from it (IPv4 by [`inet_aton`], IPv6 by
/// `inet_pton`), anything else is a name looked up in DNS. Scoped IPv6
/// (`%zone`) stays text: zone names are per machine.
pub fn key_of_resolved(h: &str) -> HostKey {
    if h.is_empty() {
        return HostKey::Empty;
    }
    if !h.contains('%') {
        if let Some(v4) = inet_aton(h) {
            return HostKey::Ipv4(v4);
        }
        if h.contains(':') {
            if let Some(v6) = host::parse_ipv6(h) {
                return HostKey::Ipv6(pieces_to_u128(&v6));
            }
        }
    }
    HostKey::Name(h.to_ascii_lowercase())
}

/// The key of a WHATWG host.
pub fn key_of_host(h: Option<&Host>) -> HostKey {
    match h {
        None | Some(Host::Empty) => HostKey::Empty,
        Some(Host::Ipv4(a)) => HostKey::Ipv4(*a),
        Some(Host::Ipv6(p)) => HostKey::Ipv6(pieces_to_u128(p)),
        Some(Host::Domain(d)) => HostKey::Name(d.clone()),
        Some(Host::Opaque(o)) => key_of_text(o.as_bytes()),
    }
}

/// A backend parser (or client).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Backend {
    /// Go 1.24.7 `net/url.Parse` + `Hostname()` / `Port()`.
    Go,
    /// CPython 3.13.18 `urllib.parse.urlsplit` + `.hostname` / `.port`.
    Python,
    /// urllib3 2.8.0 `urllib3.util.parse_url` + `.host` / `.port`.
    Urllib3,
    /// requests 2.34.2 `Session().get`: the host and port it connects to
    /// (http and https URLs only).
    Requests,
}

impl Backend {
    /// Every backend.
    pub const ALL: [Backend; 4] = [Backend::Go, Backend::Python, Backend::Urllib3, Backend::Requests];
    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Go => "go net/url",
            Backend::Python => "python urllib",
            Backend::Urllib3 => "urllib3 parse_url",
            Backend::Requests => "python requests",
        }
    }
    /// Short name (CLI, JSON keys).
    pub fn short(self) -> &'static str {
        match self {
            Backend::Go => "go",
            Backend::Python => "python",
            Backend::Urllib3 => "urllib3",
            Backend::Requests => "requests",
        }
    }
    /// Whether the backend handles URLs of this (lowercase) scheme at all:
    /// requests only fetches http and https.
    pub fn handles(self, scheme: &str) -> bool {
        self != Backend::Requests || matches!(scheme, "http" | "https")
    }
}

/// One parser's reading of the authority.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reading {
    /// Normalized host (what is compared).
    pub host: HostKey,
    /// The host exactly as the parser returns it (`hostname`), for display;
    /// bytes that are not UTF-8 appear as `\\xHH`.
    pub raw: String,
    /// Effective port (explicit or the scheme default); `None` when neither.
    pub port: Option<u32>,
    /// The parser accepts the URL but its port accessor fails (Python's
    /// `.port` raises `ValueError`; `.hostname` still works).
    pub port_invalid: bool,
    /// Userinfo present.
    pub has_userinfo: bool,
}

/// A difference between WHATWG and a backend.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Finding {
    /// Both parse, hosts differ: the filter checks one host, the client connects to another.
    HostMismatch {
        /// Which backend.
        backend: Backend,
        /// WHATWG host (where the request goes).
        whatwg: HostKey,
        /// Backend host (what the filter checks).
        other: HostKey,
    },
    /// Both parse, same host, effective ports differ.
    PortMismatch {
        /// Which backend.
        backend: Backend,
        /// WHATWG effective port.
        whatwg: Option<u32>,
        /// Backend effective port.
        other: Option<u32>,
    },
    /// WHATWG parses, the backend raises: a filter that fails open lets it through.
    BackendRejects(Backend),
    /// The backend parses, WHATWG fails: the browser/fetch would not send it.
    WhatwgRejects(Backend),
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Finding::HostMismatch { backend: Backend::Requests, whatwg, other } => {
                write!(f, "HOST MISMATCH: python requests connects to {other}, WHATWG (browser/fetch) connects to {whatwg}")
            }
            Finding::HostMismatch { backend, whatwg, other } => {
                write!(f, "HOST MISMATCH: {} sees host {other}, WHATWG (browser/fetch) connects to {whatwg}", backend.name())
            }
            Finding::PortMismatch { backend, whatwg, other } => {
                write!(f, "PORT MISMATCH: {} sees port {}, WHATWG uses {}", backend.name(), port(*other), port(*whatwg))
            }
            Finding::BackendRejects(b) => write!(f, "{} rejects it, WHATWG accepts it", b.name()),
            Finding::WhatwgRejects(b) => write!(f, "WHATWG rejects it, {} accepts it", b.name()),
        }
    }
}

/// Overall verdict.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Every parser accepts and agrees on host and port.
    Consistent,
    /// Some backend extracts a different host or port than WHATWG.
    Divergent,
    /// No disagreement on a host, but some parsers reject the URL.
    PartiallyRejected,
    /// Every parser rejects the URL.
    Rejected,
}

/// The readings of all parsers for one input.
#[derive(Clone, Debug)]
pub struct Analysis {
    /// WHATWG parse.
    pub whatwg: Result<Url, ParseError>,
    /// Go model.
    pub go: Result<go::GoUrl, go::GoError>,
    /// Python model.
    pub python: Result<python::PyUrl, python::PyError>,
    /// urllib3 model.
    pub urllib3: Result<urllib3::U3Url, urllib3::U3Error>,
    /// requests model.
    pub requests: Result<requests::Destination, requests::ReqError>,
}

/// Run every parser on `input`.
pub fn analyze(input: &str) -> Analysis {
    Analysis {
        whatwg: Url::parse(input),
        go: go::parse(input),
        python: python::urlsplit(input),
        urllib3: urllib3::parse_url(input),
        requests: requests::destination(input),
    }
}

fn port(p: Option<u32>) -> String {
    p.map(|p| p.to_string()).unwrap_or_else(|| "(invalid or none)".into())
}

fn parse_digits(p: &[u8]) -> u32 {
    p.iter().fold(0u32, |v, &d| v.saturating_mul(10).saturating_add((d - b'0') as u32))
}

impl Analysis {
    /// WHATWG reading.
    pub fn whatwg_reading(&self) -> Option<Reading> {
        let u = self.whatwg.as_ref().ok()?;
        Some(Reading {
            host: key_of_host(u.host()),
            raw: u.hostname(),
            port: u.port_or_default().map(u32::from),
            port_invalid: false,
            has_userinfo: !u.username().is_empty() || !u.password().is_empty(),
        })
    }

    /// A backend's reading (`None` when it raises).
    pub fn reading(&self, b: Backend) -> Option<Reading> {
        match b {
            Backend::Go => {
                let u = self.go.as_ref().ok()?;
                let p = u.port();
                Some(Reading {
                    host: key_of_text(u.hostname()),
                    raw: bytes_text(u.hostname()),
                    port: if p.is_empty() { default_port(&u.scheme).map(u32::from) } else { Some(parse_digits(p)) },
                    port_invalid: false,
                    has_userinfo: u.has_user,
                })
            }
            Backend::Python => {
                let u = self.python.as_ref().ok()?;
                // `.port` raising leaves the port unknown (`None`); a filter
                // that only reads `.hostname` never sees that error.
                let (port, port_invalid) = match u.port() {
                    Ok(p) => (p.map(u32::from).or_else(|| default_port(&u.scheme).map(u32::from)), false),
                    Err(_) => (None, true),
                };
                let h = u.hostname();
                Some(Reading {
                    host: h.as_deref().map(|h| key_of_text(h.as_bytes())).unwrap_or(HostKey::Empty),
                    raw: h.unwrap_or_default(),
                    port,
                    port_invalid,
                    has_userinfo: u.has_user(),
                })
            }
            Backend::Urllib3 => {
                let u = self.urllib3.as_ref().ok()?;
                let scheme = u.scheme.as_deref().unwrap_or("http"); // urllib3 treats no scheme as http
                Some(Reading {
                    host: u.host_unbracketed().map(|h| key_of_text(h.as_bytes())).unwrap_or(HostKey::Empty),
                    raw: u.host.clone().unwrap_or_default(),
                    port: u.port.map(u32::from).or_else(|| default_port(scheme).map(u32::from)),
                    port_invalid: false,
                    has_userinfo: u.auth.is_some(),
                })
            }
            Backend::Requests => {
                let d = self.requests.as_ref().ok()?;
                Some(Reading {
                    host: key_of_resolved(&d.host),
                    raw: d.host.clone(),
                    port: Some(u32::from(d.port)),
                    port_invalid: false,
                    has_userinfo: d.has_userinfo,
                })
            }
        }
    }

    /// The parsers that read a host, grouped by the host they read (in the
    /// order WHATWG, then [`Backend::ALL`]). More than one group means some
    /// filter/client pair disagrees about the destination.
    pub fn host_groups(&self) -> Vec<(HostKey, Vec<&'static str>)> {
        let mut g: Vec<(HostKey, Vec<&'static str>)> = Vec::new();
        let all = core::iter::once(("whatwg", self.whatwg_reading())).chain(Backend::ALL.iter().map(|&b| (b.short(), self.reading(b))));
        for (name, r) in all {
            let Some(r) = r else { continue };
            match g.iter_mut().find(|e| e.0 == r.host) {
                Some(e) => e.1.push(name),
                None => g.push((r.host, alloc::vec![name])),
            }
        }
        g
    }

    /// Every difference between WHATWG and the backends.
    pub fn findings(&self) -> Vec<Finding> {
        let w = self.whatwg_reading();
        let scheme = self.whatwg.as_ref().map(|u| u.scheme().to_string()).unwrap_or_default();
        let mut out = Vec::new();
        for b in Backend::ALL {
            if self.whatwg.is_ok() && !b.handles(&scheme) {
                continue;
            }
            match (&w, self.reading(b)) {
                (Some(w), Some(o)) => {
                    if w.host != o.host {
                        out.push(Finding::HostMismatch { backend: b, whatwg: w.host.clone(), other: o.host });
                    } else if o.port_invalid {
                        out.push(Finding::BackendRejects(b));
                    } else if w.port != o.port {
                        out.push(Finding::PortMismatch { backend: b, whatwg: w.port, other: o.port });
                    }
                }
                (Some(_), None) => out.push(Finding::BackendRejects(b)),
                (None, Some(_)) => out.push(Finding::WhatwgRejects(b)),
                (None, None) => {}
            }
        }
        out
    }

    /// Summary verdict.
    pub fn verdict(&self) -> Verdict {
        let f = self.findings();
        if f.iter().any(|x| matches!(x, Finding::HostMismatch { .. } | Finding::PortMismatch { .. })) {
            Verdict::Divergent
        } else if self.whatwg.is_err() && Backend::ALL.iter().all(|&b| self.reading(b).is_none()) {
            Verdict::Rejected
        } else if f.is_empty() {
            Verdict::Consistent
        } else {
            Verdict::PartiallyRejected
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Verdict::Consistent => "consistent",
            Verdict::Divergent => "DIVERGENT",
            Verdict::PartiallyRejected => "partially-rejected",
            Verdict::Rejected => "rejected",
        })
    }
}

impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.raw.is_empty() {
            f.write_str("(no host)")?;
        } else {
            write_visible(f, &self.raw)?;
        }
        if let Some(p) = self.port {
            write!(f, " port {p}")?;
        }
        if self.port_invalid {
            f.write_str(" (.port raises ValueError)")?;
        }
        if self.has_userinfo {
            f.write_str(" (userinfo)")?;
        }
        Ok(())
    }
}

/// Render a host key for messages.
pub fn show(k: &HostKey) -> String {
    k.to_string()
}
