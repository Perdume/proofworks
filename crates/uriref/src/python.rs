//! CPython 3.13 `urllib.parse.urljoin(base, url)`, the way Python programs
//! resolve links (`Lib/urllib/parse.py` of 3.13.18, with `allow_fragments`
//! left at its default).
//!
//! `urljoin` is not RFC 3986 §5.2. It resolves only for the schemes in
//! [`USES_RELATIVE`] (any other base scheme gives the reference back
//! unchanged), treats `http:g` as relative when the base is `http:`, leaves
//! dot segments in a network-path reference (`//h/a/../b`), drops empty
//! segments from a merged relative path (`a//b` becomes `a/b`), and gives back
//! an empty reference as the base, fragment and all. [`urljoin`] reproduces
//! each of these, and the `ValueError`s that `urlsplit` raises for a bad
//! bracketed host, or for a netloc that NFKC normalization would give a new
//! delimiter, in either argument.
//!
//! Python strings are code point sequences; every operation here splits at
//! ASCII characters, so working on UTF-8 `str` slices gives the same result.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

/// `urllib.parse.uses_relative`: the only schemes `urljoin` resolves against.
pub const USES_RELATIVE: &[&str] = &[
    "", "ftp", "http", "gopher", "nntp", "imap", "wais", "file", "https", "shttp", "mms", "prospero", "rtsp", "rtsps",
    "rtspu", "sftp", "svn", "svn+ssh", "ws", "wss",
];

/// `urllib.parse.uses_netloc`: schemes whose URLs carry a `//netloc`.
pub const USES_NETLOC: &[&str] = &[
    "", "ftp", "http", "gopher", "nntp", "telnet", "imap", "wais", "file", "mms", "https", "shttp", "snews", "prospero",
    "rtsp", "rtsps", "rtspu", "rsync", "svn", "svn+ssh", "sftp", "nfs", "git", "git+ssh", "ws", "wss", "itms-services",
];

/// `urllib.parse.uses_params`: schemes whose last path segment carries
/// `;params` (split off before joining and put back after).
pub const USES_PARAMS: &[&str] = &[
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu", "sip", "sips", "mms", "sftp",
    "tel",
];

/// Why `urljoin` raises `ValueError`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PyErrorKind {
    /// `Invalid IPv6 URL`: unbalanced brackets in the netloc, text before
    /// `[`, or text other than `:port` after `]`.
    InvalidIpv6Url,
    /// A bracketed host that is not an IPv6 address or a valid IPvFuture
    /// (`IPvFuture address is invalid`, `An IPv4 address cannot be in
    /// brackets`, `'…' does not appear to be an IPv4 or IPv6 address`).
    BracketedHost,
    /// `netloc '…' contains invalid characters under NFKC normalization`: a
    /// character such as U+2100 (℀) that NFKC turns into `/`, `?`, `#`, `@`
    /// or `:`.
    NfkcNetloc,
}

impl PyErrorKind {
    /// A short stable name: `invalid_ipv6_url`, `bracketed_host`, `nfkc_netloc`.
    pub fn name(self) -> &'static str {
        match self {
            PyErrorKind::InvalidIpv6Url => "invalid_ipv6_url",
            PyErrorKind::BracketedHost => "bracketed_host",
            PyErrorKind::NfkcNetloc => "nfkc_netloc",
        }
    }
}

/// A `ValueError` from `urljoin`, and which argument raised it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PyError {
    /// True when parsing the base raised; false for the reference.
    pub in_base: bool,
    /// What `urlsplit` objected to.
    pub kind: PyErrorKind,
}

impl core::fmt::Display for PyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let what = match self.kind {
            PyErrorKind::InvalidIpv6Url => "Invalid IPv6 URL",
            PyErrorKind::BracketedHost => "the bracketed host is not an IPv6 address or IPvFuture",
            PyErrorKind::NfkcNetloc => "the netloc contains characters that NFKC turns into / ? # @ or :",
        };
        let arg = if self.in_base { "base" } else { "reference" };
        write!(f, "ValueError ({arg}): {what}")
    }
}

/// The six fields of `urlparse()`.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ParseResult {
    /// `.scheme` (lower-cased).
    pub scheme: String,
    /// `.netloc`
    pub netloc: String,
    /// `.path` (without `;params`).
    pub path: String,
    /// `.params`
    pub params: String,
    /// `.query`
    pub query: String,
    /// `.fragment`
    pub fragment: String,
}

const SCHEME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-.";

/// Code points whose NFKC form contains `/`, `?`, `#`, `@` or `:` (Unicode
/// 15.1.0, the `unicodedata` of CPython 3.13). `_checknetloc` raises on any
/// of them outside `@ : # ?`.
const NFKC_DELIM: [u32; 19] = [
    0x2047, 0x2048, 0x2049, 0x2100, 0x2101, 0x2105, 0x2106, 0x2A74, 0xFE13, 0xFE16, 0xFE55, 0xFE56, 0xFE5F, 0xFE6B,
    0xFF03, 0xFF0F, 0xFF1A, 0xFF1F, 0xFF20,
];

/// `s.partition(sep)`.
fn partition(s: &str, sep: char) -> (&str, bool, &str) {
    match s.find(sep) {
        Some(i) => (&s[..i], true, &s[i + sep.len_utf8()..]),
        None => (s, false, ""),
    }
}

/// `urlsplit(url, scheme)`, returning (scheme, netloc, path, query, fragment).
fn urlsplit(url: &str, default_scheme: &str) -> Result<[String; 5], PyErrorKind> {
    // lstrip C0 control or space, then drop every tab, CR and LF.
    let url = url.trim_start_matches(|c: char| c <= ' ');
    let url: String = url.chars().filter(|&c| !matches!(c, '\t' | '\r' | '\n')).collect();
    let mut scheme: String = default_scheme
        .trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest: &str = &url;
    if let Some(i) = rest.find(':') {
        let first = rest.chars().next().unwrap_or(' ');
        if i > 0 && first.is_ascii_alphabetic() && rest[..i].chars().all(|c| SCHEME_CHARS.contains(c)) {
            scheme = rest[..i].to_ascii_lowercase();
            rest = &rest[i + 1..];
        }
    }
    let mut netloc = String::new();
    if let Some(r) = rest.strip_prefix("//") {
        let end = r.find(['/', '?', '#']).unwrap_or(r.len());
        netloc = r[..end].to_owned();
        rest = &r[end..];
        let (lb, rb) = (netloc.contains('['), netloc.contains(']'));
        if lb != rb {
            return Err(PyErrorKind::InvalidIpv6Url);
        }
        if lb && rb {
            check_bracketed_netloc(&netloc)?;
        }
    }
    let (rest, _, fragment) = partition(rest, '#');
    let (path, _, query) = partition(rest, '?');
    check_netloc(&netloc)?;
    Ok([scheme, netloc, path.to_owned(), query.to_owned(), fragment.to_owned()])
}

fn check_netloc(netloc: &str) -> Result<(), PyErrorKind> {
    if netloc.is_ascii() {
        return Ok(());
    }
    let hit = netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .any(|c| NFKC_DELIM.binary_search(&(c as u32)).is_ok());
    if hit { Err(PyErrorKind::NfkcNetloc) } else { Ok(()) }
}

fn check_bracketed_netloc(netloc: &str) -> Result<(), PyErrorKind> {
    let hp = match netloc.rfind('@') {
        Some(i) => &netloc[i + 1..],
        None => netloc,
    };
    let (before, open, bracketed) = partition(hp, '[');
    let hostname = if open {
        if !before.is_empty() {
            return Err(PyErrorKind::InvalidIpv6Url);
        }
        let (h, _, port) = partition(bracketed, ']');
        if !port.is_empty() && !port.starts_with(':') {
            return Err(PyErrorKind::InvalidIpv6Url);
        }
        h
    } else {
        partition(hp, ':').0
    };
    check_bracketed_host(hostname)
}

fn check_bracketed_host(h: &str) -> Result<(), PyErrorKind> {
    if h.starts_with(['v', 'V']) {
        // \A[vV][a-fA-F0-9]+\..+\Z  ('.' matches anything but '\n', which is gone)
        let b = &h[1..];
        let hex = b.bytes().take_while(u8::is_ascii_hexdigit).count();
        let ok = hex > 0 && b[hex..].starts_with('.') && b.len() > hex + 1;
        return if ok { Ok(()) } else { Err(PyErrorKind::BracketedHost) };
    }
    if ipv4(h).is_some() {
        return Err(PyErrorKind::BracketedHost); // "An IPv4 address cannot be in brackets"
    }
    if ipv6_address(h) { Ok(()) } else { Err(PyErrorKind::BracketedHost) }
}

/// `ipaddress.IPv4Address(s)` (strict dotted quad, no leading zeros).
fn ipv4(s: &str) -> Option<u32> {
    if s.contains('/') || s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut v: u32 = 0;
    for p in parts {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.len() > 3 {
            return None;
        }
        if p != "0" && p.starts_with('0') {
            return None;
        }
        let n: u32 = p.parse().ok()?;
        if n > 255 {
            return None;
        }
        v = v << 8 | n;
    }
    Some(v)
}

/// `ipaddress.IPv6Address(s)` accepts `s` (with an optional `%scope`).
fn ipv6_address(s: &str) -> bool {
    if s.contains('/') {
        return false;
    }
    let (addr, sep, scope) = partition(s, '%');
    if sep && (scope.is_empty() || scope.contains('%')) {
        return false;
    }
    ipv6_int(addr).is_some()
}

/// `IPv6Address._ip_int_from_string`.
fn ipv6_int(s: &str) -> Option<u128> {
    if s.is_empty() || s.chars().count() > 45 {
        return None;
    }
    // split(':', maxsplit=9)
    let mut parts: Vec<String> = Vec::new();
    let mut rest = s;
    while parts.len() < 9 {
        match rest.find(':') {
            Some(i) => {
                parts.push(String::from(&rest[..i]));
                rest = &rest[i + 1..];
            }
            None => break,
        }
    }
    parts.push(String::from(rest));
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|p| p.contains('.')) {
        let v4 = ipv4(&parts.pop()?)?;
        parts.push(alloc::format!("{:x}", (v4 >> 16) & 0xFFFF));
        parts.push(alloc::format!("{:x}", v4 & 0xFFFF));
    }
    if parts.len() > 9 {
        return None;
    }
    let n = parts.len();
    let mut skip: Option<usize> = None;
    for (i, p) in parts.iter().enumerate().take(n - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return None;
            }
            skip = Some(i);
        }
    }
    let (hi, lo, skipped);
    if let Some(si) = skip {
        let mut h = si;
        let mut l = n - si - 1;
        if parts[0].is_empty() {
            h -= 1;
            if h != 0 {
                return None;
            }
        }
        if parts[n - 1].is_empty() {
            l -= 1;
            if l != 0 {
                return None;
            }
        }
        let sk = 8i32 - (h + l) as i32;
        if sk < 1 {
            return None;
        }
        (hi, lo, skipped) = (h, l, sk as u32);
    } else {
        if n != 8 || parts[0].is_empty() || parts[n - 1].is_empty() {
            return None;
        }
        (hi, lo, skipped) = (n, 0, 0);
    }
    let hextet = |p: &str| -> Option<u128> {
        if !p.bytes().all(|b| b.is_ascii_hexdigit()) || p.len() > 4 || p.is_empty() {
            return None;
        }
        u128::from_str_radix(p, 16).ok()
    };
    let mut ip: u128 = 0;
    for p in parts.iter().take(hi) {
        ip = ip << 16 | hextet(p)?;
    }
    ip = ip.checked_shl(16 * skipped).unwrap_or(0);
    for p in &parts[n - lo..] {
        ip = ip << 16 | hextet(p)?;
    }
    Some(ip)
}

/// `urlparse(url, scheme)`: `urlsplit` plus `;params` split off the last
/// path segment for [`USES_PARAMS`] schemes.
pub fn urlparse(url: &str, default_scheme: &str) -> Result<ParseResult, PyErrorKind> {
    let [scheme, netloc, path, query, fragment] = urlsplit(url, default_scheme)?;
    let (path, params) = if USES_PARAMS.contains(&scheme.as_str()) && path.contains(';') {
        // _splitparams: the ';' after the last '/', else the first ';'.
        let i = match path.rfind('/') {
            Some(slash) => path[slash..].find(';').map(|j| slash + j),
            None => path.find(';'),
        };
        match i {
            Some(i) => (path[..i].to_owned(), path[i + 1..].to_owned()),
            None => (path, String::new()),
        }
    } else {
        (path, String::new())
    };
    Ok(ParseResult { scheme, netloc, path, params, query, fragment })
}

/// `urlunparse((scheme, netloc, path, params, query, fragment))`.
pub fn urlunparse(p: &ParseResult) -> String {
    let mut url = p.path.clone();
    if !p.params.is_empty() {
        url.push(';');
        url.push_str(&p.params);
    }
    let mut out = String::new();
    if !p.scheme.is_empty() {
        out.push_str(&p.scheme);
        out.push(':');
    }
    if !p.netloc.is_empty() {
        out.push_str("//");
        out.push_str(&p.netloc);
        if !url.is_empty() && !url.starts_with('/') {
            out.push('/');
        }
    } else if url.starts_with("//")
        || (!p.scheme.is_empty() && USES_NETLOC.contains(&p.scheme.as_str()) && (url.is_empty() || url.starts_with('/')))
    {
        out.push_str("//");
    }
    out.push_str(&url);
    if !p.query.is_empty() {
        out.push('?');
        out.push_str(&p.query);
    }
    if !p.fragment.is_empty() {
        out.push('#');
        out.push_str(&p.fragment);
    }
    out
}

/// Which branch of `urljoin` produced its result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JoinStep {
    /// The base was empty: the reference is returned as given.
    EmptyBase,
    /// The reference was empty: the base is returned as given, fragment
    /// included.
    EmptyReference,
    /// The reference is returned as given: its scheme differs from the
    /// base's (`base_scheme_relative` true), or the base's scheme is not in
    /// [`USES_RELATIVE`] (`base_scheme_relative` false).
    Unchanged {
        /// Whether the base's scheme is one `urljoin` resolves against.
        base_scheme_relative: bool,
    },
    /// The reference has its own netloc: it is put back together with the
    /// base's scheme, dot segments left in place.
    NetworkPath,
    /// The reference has no path (and no `;params`): the base's path is kept,
    /// and the base's query when the reference has none.
    NoPath,
    /// The path was resolved.
    Merged {
        /// The reference's path starts with `/` (the base path is ignored).
        absolute: bool,
        /// Empty segments were dropped from a merged relative path
        /// (`a//b` became `a/b`).
        dropped_empty: bool,
    },
}

/// `urllib.parse.urljoin(base, url)` of CPython 3.13.
///
/// ```
/// use uriref::python::urljoin;
/// let base = "http://a/b/c/d;p?q";
/// assert_eq!(urljoin(base, "../g").unwrap(), "http://a/b/g");
/// assert_eq!(urljoin(base, "http:g").unwrap(), "http://a/b/c/g"); // not strict
/// assert_eq!(urljoin(base, "x//y").unwrap(), "http://a/b/c/x/y"); // empty segment dropped
/// assert_eq!(urljoin("s3://bucket/a/b", "c").unwrap(), "c");      // s3 is not in uses_relative
/// assert_eq!(urljoin("http://a/b#f", "").unwrap(), "http://a/b#f");
/// ```
pub fn urljoin(base: &str, url: &str) -> Result<String, PyError> {
    urljoin_step(base, url).map(|(s, _)| s)
}

/// [`urljoin`], and the branch that produced the result.
pub fn urljoin_step(base: &str, url: &str) -> Result<(String, JoinStep), PyError> {
    if base.is_empty() {
        return Ok((url.to_owned(), JoinStep::EmptyBase));
    }
    if url.is_empty() {
        return Ok((base.to_owned(), JoinStep::EmptyReference));
    }
    let b = urlparse(base, "").map_err(|kind| PyError { in_base: true, kind })?;
    let mut r = urlparse(url, &b.scheme).map_err(|kind| PyError { in_base: false, kind })?;
    if r.scheme != b.scheme || !USES_RELATIVE.contains(&r.scheme.as_str()) {
        let base_scheme_relative = USES_RELATIVE.contains(&b.scheme.as_str());
        return Ok((url.to_owned(), JoinStep::Unchanged { base_scheme_relative }));
    }
    if USES_NETLOC.contains(&r.scheme.as_str()) {
        if !r.netloc.is_empty() {
            return Ok((urlunparse(&r), JoinStep::NetworkPath));
        }
        r.netloc = b.netloc.clone();
    }
    if r.path.is_empty() && r.params.is_empty() {
        r.path = b.path;
        r.params = b.params;
        if r.query.is_empty() {
            r.query = b.query;
        }
        return Ok((urlunparse(&r), JoinStep::NoPath));
    }

    let absolute = r.path.starts_with('/');
    let mut dropped_empty = false;
    let mut base_parts: Vec<&str> = b.path.split('/').collect();
    if base_parts.last().is_some_and(|s| !s.is_empty()) {
        base_parts.pop();
    }
    let segments: Vec<&str> = if absolute {
        r.path.split('/').collect()
    } else {
        let mut all: Vec<&str> = base_parts;
        all.extend(r.path.split('/'));
        // segments[1:-1] = filter(None, segments[1:-1])
        if all.len() > 2 {
            let last = all.len() - 1;
            let mut kept: Vec<&str> = Vec::with_capacity(all.len());
            kept.push(all[0]);
            kept.extend(all[1..last].iter().copied().filter(|s| !s.is_empty()));
            kept.push(all[last]);
            // A visible `//` was lost when the base's directory (up to its
            // last `/`) followed by the reference has an empty segment in the
            // middle; the empty string a trailing `/` of the base leaves in
            // base_parts is not one.
            let cut = b.path.rfind('/').map_or(0, |i| i + 1);
            let merged = alloc::format!("{}{}", &b.path[..cut], r.path);
            let parts: Vec<&str> = merged.split('/').collect();
            dropped_empty = parts.len() > 2 && parts[1..parts.len() - 1].iter().any(|x| x.is_empty());
            kept
        } else {
            all
        }
    };
    let mut resolved: Vec<&str> = Vec::new();
    for seg in &segments {
        match *seg {
            ".." => {
                resolved.pop();
            }
            "." => {}
            s => resolved.push(s),
        }
    }
    if matches!(segments.last(), Some(&".") | Some(&"..")) {
        resolved.push("");
    }
    let joined = resolved.join("/");
    r.path = if joined.is_empty() { "/".to_owned() } else { joined };
    Ok((urlunparse(&r), JoinStep::Merged { absolute, dropped_empty }))
}
