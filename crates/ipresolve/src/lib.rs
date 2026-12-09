//! Read IP and host strings the way the C library under `connect()` reads
//! them, so an SSRF filter judges the address that will really be dialed.
//!
//! Language validators reject the legacy forms that the C resolver accepts.
//! Python's `ipaddress`, Go's `net.ParseIP` and Rust's `str::parse::<IpAddr>`
//! all call `0177.0.0.1`, `0x7f.1`, `2130706433` and `127.1` invalid, while
//! `getaddrinfo` (and therefore `TcpStream::connect`, `requests`, `curl`, ...)
//! dials 127.0.0.1 for every one of them. A filter that says "not an IP, so a
//! hostname, so allowed" lets them through.
//!
//! This crate models the C side exactly, for glibc 2.39 ([`glibc`]) and musl
//! 1.2 on 64- and 32-bit targets ([`musl`]), and its test suite checks every
//! model function against the real libraries. On top of that it classifies
//! addresses against the IANA special-purpose registries ([`class`]) and
//! gives a one-call verdict ([`check`]).
//!
//! ```
//! use ipresolve::{check, Policy, Reason, Verdict};
//!
//! // Rust's own parser says this is not an IP address...
//! assert!("0177.0.0.1".parse::<std::net::IpAddr>().is_err());
//! // ...but getaddrinfo dials 127.0.0.1.
//! match check(b"0177.0.0.1", &Policy::default()) {
//!     Verdict::Block(Reason::NotPublic { dials, .. }) => assert_eq!(dials.to_string(), "127.0.0.1"),
//!     v => panic!("{v:?}"),
//! }
//! assert!(matches!(check(b"example.com", &Policy::default()), Verdict::Resolve));
//! assert!(matches!(check(b"8.8.8.8", &Policy::default()), Verdict::Allow(_)));
//! ```
//!
//! `no_std`, `forbid(unsafe_code)`, no dependencies. The `std` feature (default) adds
//! [`net`]: resolve-then-check helpers that hand back vetted socket
//! addresses, so the check and the connection use the same IPs.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "std")]
extern crate std;

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub mod class;
mod cstr;
pub mod glibc;
pub mod musl;
#[cfg(feature = "std")]
pub mod net;

pub use class::{Info, Kind, classify};

/// Address family hint (`ai_family`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Family {
    /// `AF_UNSPEC`: what `TcpStream::connect`, `curl` and most clients pass.
    #[default]
    Unspec,
    /// `AF_INET`.
    Inet,
    /// `AF_INET6`.
    Inet6,
}

/// The `getaddrinfo` hints that change how a host string is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Hints {
    /// `ai_family`.
    pub family: Family,
    /// `AI_NUMERICHOST`: never look the name up.
    pub numeric_host: bool,
    /// `AI_V4MAPPED`: with `AF_INET6`, return IPv4 results as `::ffff:a.b.c.d`.
    pub v4mapped: bool,
    /// `AI_CANONNAME`: glibc then skips its `gethostbyname` shortcut.
    pub canonname: bool,
}

impl Hints {
    /// Hints with the given family and no flags.
    pub const fn family(family: Family) -> Self {
        Hints { family, numeric_host: false, v4mapped: false, canonname: false }
    }
    /// The same hints with `AI_NUMERICHOST`.
    pub const fn numeric(mut self) -> Self {
        self.numeric_host = true;
        self
    }
    /// The same hints with `AI_V4MAPPED`.
    pub const fn v4mapped(mut self) -> Self {
        self.v4mapped = true;
        self
    }
}

/// One resolved address: what ends up in `sockaddr_in` / `sockaddr_in6`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Addr {
    /// The address.
    pub ip: IpAddr,
    /// `sin6_scope_id` (always 0 for IPv4).
    pub scope_id: u32,
}

impl Addr {
    fn v4(a: Ipv4Addr) -> Self {
        Addr { ip: IpAddr::V4(a), scope_id: 0 }
    }
    fn v6(a: Ipv6Addr, scope_id: u32) -> Self {
        Addr { ip: IpAddr::V6(a), scope_id }
    }
}

/// `getaddrinfo` errors the numeric path can produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GaiError {
    /// `EAI_NONAME` (-2).
    NoName,
    /// `EAI_ADDRFAMILY` (-9, glibc): a literal of the other family.
    AddrFamily,
    /// `EAI_NODATA` (-5, musl): a literal of the other family.
    NoData,
}

impl GaiError {
    /// The C error code (glibc and musl agree on these three values).
    pub const fn code(self) -> i32 {
        match self {
            GaiError::NoName => -2,
            GaiError::AddrFamily => -9,
            GaiError::NoData => -5,
        }
    }
}

/// What `getaddrinfo` does with a host string before any name service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gai {
    /// A numeric host: this address, no lookup.
    Addr(Addr),
    /// Not numeric: the name goes to `/etc/hosts`, DNS and the other name
    /// services unchanged.
    Lookup,
    /// Fails without any lookup.
    Error(GaiError),
}

/// Outcome of glibc's digits-and-dots shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DigitsDots {
    /// Not handled: the name goes on to NSS.
    NotHandled,
    /// Handled: `HOST_NOT_FOUND`, no lookup.
    NotFound,
    /// Handled: this address.
    Found(IpAddr),
}

/// The kernel's interface table, for IPv6 scope ids such as `fe80::1%eth0`.
///
/// The models call this with the name the kernel would look up: at most 15
/// bytes, alias suffix (`:...`) removed, after each libc's own length rule.
pub trait Interfaces {
    /// The interface index of `name`, or 0 if there is no such interface.
    fn if_nametoindex(&self, name: &[u8]) -> u32;
}

/// A host with no interfaces: every interface name is unknown.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoInterfaces;

impl Interfaces for NoInterfaces {
    fn if_nametoindex(&self, _: &[u8]) -> u32 {
        0
    }
}

/// Assume every non-empty interface name exists (index 1). [`check`] uses
/// this: whether `fe80::1%eth0` resolves depends on the host, but the
/// address is link-local either way.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnyInterface;

impl Interfaces for AnyInterface {
    fn if_nametoindex(&self, name: &[u8]) -> u32 {
        if name.is_empty() { 0 } else { 1 }
    }
}

impl<F: Fn(&[u8]) -> u32> Interfaces for F {
    fn if_nametoindex(&self, name: &[u8]) -> u32 {
        self(name)
    }
}

impl Interfaces for [(&str, u32)] {
    fn if_nametoindex(&self, name: &[u8]) -> u32 {
        self.iter().find(|(n, _)| n.as_bytes() == name).map_or(0, |&(_, i)| i)
    }
}

/// Which C library reads the string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Libc {
    /// GNU C library (Debian, Ubuntu, RHEL, most distributions).
    Glibc,
    /// musl (Alpine and other musl-based images), 64-bit.
    Musl,
    /// musl on a 32-bit target (i386, armv7).
    Musl32,
}

impl Libc {
    /// `getaddrinfo` up to the name services, for this library.
    pub fn getaddrinfo(self, name: &[u8], hints: Hints, ifs: &dyn Interfaces) -> Gai {
        match self {
            Libc::Glibc => glibc::getaddrinfo(name, hints, ifs),
            Libc::Musl => musl::getaddrinfo(name, hints, ifs),
            Libc::Musl32 => musl::getaddrinfo_word(name, hints, ifs, musl::Word::Ilp32),
        }
    }
    /// `inet_aton` for this library.
    pub fn inet_aton(self, s: &[u8]) -> Option<Ipv4Addr> {
        match self {
            Libc::Glibc => glibc::inet_aton(s),
            Libc::Musl => musl::inet_aton(s),
            Libc::Musl32 => musl::inet_aton_word(s, musl::Word::Ilp32),
        }
    }
}

/// How an IPv4 literal is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// Strict dotted quad (what `inet_pton` and language parsers accept), or
    /// any IPv6 literal.
    Strict,
    /// Only `inet_aton` reads it: octal or hex parts, fewer than four parts,
    /// or leading zeros (`0177.0.0.1`, `0x7f.1`, `2130706433`, `127.1`).
    Legacy,
}

/// The form of a numeric host string that resolved to `ip`.
pub fn form(host: &[u8], ip: IpAddr) -> Form {
    match ip {
        IpAddr::V4(_) if glibc::inet_pton4(host).is_none() && glibc::inet_pton6(strip_scope(host)).is_none() => Form::Legacy,
        _ => Form::Strict,
    }
}

fn strip_scope(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == b'%') {
        Some(p) => &s[..p],
        None => s,
    }
}

/// An address range for [`Policy::allow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cidr {
    /// Network address.
    pub addr: IpAddr,
    /// Prefix length.
    pub len: u8,
}

impl Cidr {
    /// `addr/len`.
    pub const fn new(addr: IpAddr, len: u8) -> Self {
        Cidr { addr, len }
    }
    /// Whether `ip` is inside the range (same family only).
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let len = self.len.min(32) as u32;
                len == 0 || (u32::from(n) ^ u32::from(a)) >> (32 - len) == 0
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let len = self.len.min(128) as u32;
                len == 0 || (u128::from(n) ^ u128::from(a)) >> (128 - len) == 0
            }
            _ => false,
        }
    }
}

/// What [`check`] lets through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Policy<'a> {
    /// Model glibc (default `true`).
    pub glibc: bool,
    /// Model 64-bit musl (default `true`). With more than one library, a
    /// string they read differently is blocked.
    pub musl: bool,
    /// Model 32-bit musl (default `true`).
    pub musl32: bool,
    /// Accept legacy IPv4 forms such as `010.010.010.010` when the address
    /// is public (default `false`: other components may read them differently).
    pub allow_legacy_forms: bool,
    /// Accept single-label names such as `metadata` (default `false`: they
    /// pick up resolver search domains, `metadata` is the GCP metadata server).
    pub allow_single_label: bool,
    /// Accept `localhost`, `*.localhost` and the usual `/etc/hosts` loopback
    /// names without resolving them (default `false`).
    pub allow_local_names: bool,
    /// Ranges to allow even though they are not public.
    pub allow: &'a [Cidr],
}

impl Default for Policy<'_> {
    fn default() -> Self {
        Policy { glibc: true, musl: true, musl32: true, allow_legacy_forms: false, allow_single_label: false, allow_local_names: false, allow: &[] }
    }
}

impl<'a> Policy<'a> {
    /// The default policy with extra allowed ranges.
    pub fn with_allow(mut self, allow: &'a [Cidr]) -> Self {
        self.allow = allow;
        self
    }
    /// The same policy modeling only `libc`.
    pub fn only(mut self, libc: Libc) -> Self {
        self.glibc = libc == Libc::Glibc;
        self.musl = libc == Libc::Musl;
        self.musl32 = libc == Libc::Musl32;
        self
    }
    /// The same policy with legacy forms allowed (judged by their address).
    pub fn allow_legacy_forms(mut self, yes: bool) -> Self {
        self.allow_legacy_forms = yes;
        self
    }
    /// The same policy with single-label names allowed.
    pub fn allow_single_label(mut self, yes: bool) -> Self {
        self.allow_single_label = yes;
        self
    }
}

/// Why [`check`] blocked a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reason {
    /// The host is a literal that dials a non-public address.
    NotPublic {
        /// The address as `getaddrinfo` returns it.
        ip: IpAddr,
        /// The address `connect()` reaches (the IPv4 inside `::ffff:a.b.c.d`).
        dials: IpAddr,
        /// Its classification.
        info: Info,
    },
    /// A public address written in a legacy form only `inet_aton` reads.
    LegacyForm(IpAddr),
    /// glibc and musl read the string differently.
    LibcsDisagree,
    /// `inet_aton`/`inet_addr` read an address from the start of the string
    /// and ignore the rest after a space (`"127.0.0.1 x"`).
    InetAtonPrefix(Ipv4Addr),
    /// Contains a NUL byte: C sees only the part before it.
    Nul,
    /// Empty.
    Empty,
    /// Not a hostname: characters other than letters, digits, `-`, `_`, `.`,
    /// an empty label, a label over 63 bytes or a name over 253 bytes.
    InvalidHostname,
    /// Non-ASCII: convert with IDNA first.
    NonAscii,
    /// Ends in a numeric label but is not an address for `getaddrinfo`
    /// (`1.2.3.4.5`, `127.0.0.1.`, `256.1.1.1`): URL parsers and resolvers
    /// disagree about these.
    NumericName,
    /// `localhost`, `*.localhost` or another conventional loopback name.
    LocalName,
    /// A name without dots, which resolver search domains turn into an
    /// internal name.
    SingleLabel,
    /// `getaddrinfo` fails on it without a lookup.
    Unresolvable(GaiError),
}

/// The result of [`check`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A literal for a public address: connect to exactly this address.
    Allow(IpAddr),
    /// An ordinary hostname: resolve it, then pass every address to
    /// [`check_ip`] and connect only to those (see [`net::resolve`]).
    Resolve,
    /// Do not connect.
    Block(Reason),
}

/// Whether `policy` lets a connection reach `ip` (for addresses that came
/// from DNS). IPv4-mapped addresses are judged by the IPv4 they carry.
pub fn check_ip(ip: IpAddr, policy: &Policy) -> Result<(), Reason> {
    let dials = class::effective(ip);
    if policy.allow.iter().any(|c| c.contains(dials) || c.contains(ip)) {
        return Ok(());
    }
    let info = classify(dials);
    if info.is_public() { Ok(()) } else { Err(Reason::NotPublic { ip, dials, info }) }
}

const LOCAL_NAMES: &[&[u8]] = &[
    b"localhost",
    b"localhost.localdomain",
    b"localhost4",
    b"localhost4.localdomain4",
    b"localhost6",
    b"localhost6.localdomain6",
    b"ip6-localhost",
    b"ip6-loopback",
];

/// Decide what to do with a host string (for example the host of a URL,
/// without brackets) before connecting to it, the way `connect()` would read
/// it through `getaddrinfo(AF_UNSPEC)` on glibc and/or musl.
pub fn check(host: &[u8], policy: &Policy) -> Verdict {
    use Verdict::Block;
    if host.is_empty() {
        return Block(Reason::Empty);
    }
    if host.contains(&0) {
        return Block(Reason::Nul);
    }
    let hints = Hints::default();
    let mut seen: Option<Gai> = None;
    for libc in [Libc::Glibc, Libc::Musl, Libc::Musl32] {
        let on = match libc {
            Libc::Glibc => policy.glibc,
            Libc::Musl => policy.musl,
            Libc::Musl32 => policy.musl32,
        };
        if !on {
            continue;
        }
        let g = libc.getaddrinfo(host, hints, &AnyInterface);
        let same = match (seen, g) {
            (None, _) => true,
            (Some(Gai::Addr(a)), Gai::Addr(b)) => a.ip == b.ip,
            (Some(Gai::Lookup), Gai::Lookup) => true,
            (Some(Gai::Error(_)), Gai::Error(_)) => true,
            _ => false,
        };
        if !same {
            return Block(Reason::LibcsDisagree);
        }
        seen = Some(g);
    }
    match seen {
        None => Block(Reason::LibcsDisagree),
        Some(Gai::Error(e)) => Block(Reason::Unresolvable(e)),
        Some(Gai::Addr(a)) => {
            if let Err(r) = check_ip(a.ip, policy) {
                return Block(r);
            }
            if !policy.allow_legacy_forms && form(host, a.ip) == Form::Legacy {
                return Block(Reason::LegacyForm(a.ip));
            }
            Verdict::Allow(a.ip)
        }
        Some(Gai::Lookup) => check_name(host, policy),
    }
}

fn check_name(host: &[u8], policy: &Policy) -> Verdict {
    use Verdict::Block;
    if policy.glibc {
        if let Some(a) = glibc::inet_aton(host) {
            return Block(Reason::InetAtonPrefix(a));
        }
    }
    if !host.is_ascii() {
        return Block(Reason::NonAscii);
    }
    let name = host.strip_suffix(b".").unwrap_or(host);
    if name.is_empty() || name.len() > 253 {
        return Block(Reason::InvalidHostname);
    }
    for label in name.split(|&b| b == b'.') {
        if label.is_empty() || label.len() > 63 || !label.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Block(Reason::InvalidHostname);
        }
    }
    let last = name.rsplit(|&b| b == b'.').next().unwrap_or(name);
    let numeric =
        last.iter().all(u8::is_ascii_digit) || (last.len() >= 2 && last[0] == b'0' && (last[1] | 0x20) == b'x' && last[2..].iter().all(u8::is_ascii_hexdigit));
    if numeric {
        return Block(Reason::NumericName);
    }
    if !policy.allow_local_names {
        let is_local =
            LOCAL_NAMES.iter().any(|l| name.eq_ignore_ascii_case(l)) || (name.len() > 10 && name[name.len() - 10..].eq_ignore_ascii_case(b".localhost"));
        if is_local {
            return Block(Reason::LocalName);
        }
    }
    if !policy.allow_single_label && !name.contains(&b'.') {
        return Block(Reason::SingleLabel);
    }
    Verdict::Resolve
}

/// [`check`] for a URL host as `url::Url::host_str` returns it: IPv6 inside
/// brackets. The bracketed text must be a plain IPv6 literal.
pub fn check_url_host(host: &str, policy: &Policy) -> Verdict {
    let b = host.as_bytes();
    if b.first() == Some(&b'[') {
        if b.last() != Some(&b']') || b.len() < 3 {
            return Verdict::Block(Reason::InvalidHostname);
        }
        let inner = &b[1..b.len() - 1];
        if glibc::inet_pton6(inner).is_none() || inner.contains(&0) {
            return Verdict::Block(Reason::InvalidHostname);
        }
        return check(inner, policy);
    }
    check(b, policy)
}
